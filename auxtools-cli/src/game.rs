use std::{
	collections::HashMap,
	io::{BufRead, BufReader, Read},
	path::{Path, PathBuf},
	process::{Command, Stdio},
	sync::Arc,
	thread::JoinHandle
};

pub use auxtools_protocol::DEBUG_VAR;
use auxtools_protocol::{RUN_WITHOUT_WAITING, WAIT_FOR_DEBUGGER};

pub struct Launch<'a> {
	pub program: PathBuf,
	pub dmb: &'a Path,
	pub args: &'a [String],
	pub env: &'a HashMap<String, String>,
	pub debug: Option<(PathBuf, bool)>
}

pub struct Game {
	pid: u32,
	threads: Vec<JoinHandle<()>>,
	#[cfg(windows)]
	job: Option<windows::Job>
}

impl Game {
	pub fn start(
		launch: Launch,
		output: impl Fn(&'static str, String) + Send + Sync + 'static,
		exited: impl FnOnce(Option<i32>) + Send + 'static
	) -> Result<Self, String> {
		let output: Output = Arc::new(output);
		let mut command = Command::new(&launch.program);
		command
			.arg(launch.dmb)
			.args(launch.args)
			.envs(launch.env)
			.stdin(Stdio::null())
			.stdout(Stdio::piped())
			.stderr(Stdio::piped());
		if let Some(dir) = launch.dmb.parent().filter(|dir| !dir.as_os_str().is_empty()) {
			command.current_dir(dir);
		}
		command.env_remove("AUXTOOLS_DEBUG_DLL");
		if let Some((_, wait)) = &launch.debug {
			command.env(DEBUG_VAR, if *wait { WAIT_FOR_DEBUGGER } else { RUN_WITHOUT_WAITING });
		}

		#[cfg(unix)]
		{
			use std::os::unix::process::CommandExt;

			if let Some(bin) = launch.program.parent() {
				let paths = std::env::var_os("LD_LIBRARY_PATH")
					.map(|old| std::env::join_paths(std::iter::once(bin.to_owned()).chain(std::env::split_paths(&old))));
				match paths {
					Some(Ok(paths)) => command.env("LD_LIBRARY_PATH", paths),
					_ => command.env("LD_LIBRARY_PATH", bin)
				};
			}
			if let Some((library, _)) = &launch.debug {
				command.env("LD_PRELOAD", library);
			}
			unsafe {
				command.pre_exec(|| {
					libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
					libc::setpgid(0, 0);
					Ok(())
				});
			}
		}

		#[cfg(windows)]
		{
			use std::os::windows::process::CommandExt;
			command.creation_flags(winapi::um::winbase::CREATE_SUSPENDED | winapi::um::winbase::CREATE_NEW_PROCESS_GROUP);
		}

		let mut child = command
			.spawn()
			.map_err(|e| format!("could not start {}: {}", launch.program.display(), e))?;
		let pid = child.id();

		#[cfg(windows)]
		let job = {
			use std::os::windows::io::AsRawHandle;

			let process = child.as_raw_handle() as winapi::um::winnt::HANDLE;
			let job = windows::Job::new(process);
			let started = launch
				.debug
				.as_ref()
				.map_or(Ok(()), |(library, _)| crate::inject::attach_on_entry(process, library))
				.and_then(|()| crate::inject::resume(pid));
			if let Err(e) = started {
				let _ = child.kill();
				return Err(e);
			}
			job
		};

		output(
			"console",
			format!(
				"Started {} (process {})
",
				launch.program.file_name().unwrap_or(launch.program.as_os_str()).to_string_lossy(),
				pid
			)
		);
		#[cfg(windows)]
		let job = job
			.inspect_err(|e| {
				output(
					"console",
					format!(
						"warning: {}. The world's child processes will not be terminated with it, and the world will keep running if the launcher \
						 exits.\n",
						e
					)
				)
			})
			.ok();
		let mut threads = vec![];
		threads.extend(child.stdout.take().and_then(|stdout| relay(stdout, output.clone(), "stdout")));
		threads.extend(child.stderr.take().and_then(|stderr| relay(stderr, output.clone(), "stderr")));
		threads.push(
			std::thread::Builder::new()
				.name("game".to_owned())
				.spawn(move || {
					let code = child.wait().ok().and_then(|status| status.code());
					exited(code);
				})
				.map_err(|e| e.to_string())?
		);

		Ok(Self {
			pid,
			threads,
			#[cfg(windows)]
			job
		})
	}

	pub fn kill(&self) {
		#[cfg(unix)]
		unsafe {
			libc::kill(self.pid as i32, libc::SIGKILL);
		}
		#[cfg(windows)]
		match &self.job {
			Some(job) => job.kill(),
			None => crate::local::kill(self.pid)
		}
	}

	pub const fn pid(&self) -> u32 {
		self.pid
	}

	pub fn wait(&mut self) {
		for thread in self.threads.drain(..) {
			let _ = thread.join();
		}
	}
}

type Output = Arc<dyn Fn(&'static str, String) + Send + Sync>;

fn relay(stream: impl Read + Send + 'static, output: Output, category: &'static str) -> Option<JoinHandle<()>> {
	std::thread::Builder::new()
		.name(format!("{} relay", category))
		.spawn(move || {
			let mut reader = BufReader::new(stream);
			let mut line = vec![];
			while matches!(reader.read_until(b'\n', &mut line), Ok(n) if n > 0) {
				output(category, String::from_utf8_lossy(&line).into_owned());
				line.clear();
			}
		})
		.ok()
}

#[cfg(windows)]
mod windows {
	use std::{mem::size_of, ptr::null_mut};

	use winapi::{
		shared::minwindef::FALSE,
		um::{
			handleapi::CloseHandle,
			jobapi2::{AssignProcessToJobObject, CreateJobObjectW, SetInformationJobObject, TerminateJobObject},
			winnt::{JobObjectExtendedLimitInformation, HANDLE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE}
		}
	};

	pub struct Job(HANDLE);

	unsafe impl Send for Job {}

	impl Job {
		pub fn new(process: HANDLE) -> Result<Self, String> {
			unsafe {
				let job = CreateJobObjectW(null_mut(), null_mut());
				if job.is_null() {
					return Err(format!("could not create job object: {}", std::io::Error::last_os_error()));
				}
				let job = Self(job);

				let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
				limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
				let set = SetInformationJobObject(
					job.0,
					JobObjectExtendedLimitInformation,
					&mut limits as *mut _ as *mut _,
					size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32
				);
				if set == FALSE {
					return Err(format!("could not configure a job object: {}", std::io::Error::last_os_error()));
				}
				if AssignProcessToJobObject(job.0, process) == FALSE {
					return Err(format!(
						"could not assign the world process to a job object: {}",
						std::io::Error::last_os_error()
					));
				}
				Ok(job)
			}
		}

		pub fn kill(&self) {
			unsafe {
				TerminateJobObject(self.0, 1);
			}
		}
	}

	impl Drop for Job {
		fn drop(&mut self) {
			unsafe {
				CloseHandle(self.0);
			}
		}
	}

	#[cfg(test)]
	mod tests {
		use std::{
			os::windows::io::AsRawHandle,
			process::{Child, Command, Stdio}
		};

		use super::Job;

		fn cmd(line: &str) -> Child {
			Command::new("cmd").args(["/c", line]).stdout(Stdio::null()).spawn().unwrap()
		}

		#[test]
		fn the_job_ends_the_world_in_it() {
			let mut world = cmd("ping -n 60 127.0.0.1");
			let job = Job::new(world.as_raw_handle() as _).unwrap();
			job.kill();
			assert_eq!(world.wait().unwrap().code(), Some(1));
		}

		#[test]
		fn a_world_that_cannot_join_the_job_is_an_error() {
			use winapi::um::{handleapi::CloseHandle, processthreadsapi::OpenProcess, winnt::PROCESS_QUERY_LIMITED_INFORMATION};

			let mut world = Command::new("ping")
				.args(["-n", "60", "127.0.0.1"])
				.stdout(Stdio::null())
				.spawn()
				.unwrap();
			let without_quota_access = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, world.id()) };
			assert!(!without_quota_access.is_null());
			let job = Job::new(without_quota_access);
			unsafe { CloseHandle(without_quota_access) };
			let _ = world.kill();
			let _ = world.wait();
			assert!(
				job.as_ref()
					.is_err_and(|e| e.starts_with("could not assign the world process to a job object: ")),
				"{:?}",
				job.err()
			);
		}
	}
}
