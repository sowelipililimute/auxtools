use super::*;
use crate::profile;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ProfileArguments {
	action: String,
	#[serde(default)]
	procs: Vec<String>,
	#[serde(default = "listed")]
	top: usize
}

const fn listed() -> usize {
	40
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Profiling {
	#[default]
	Off,
	Running,
	Ended(ProfileEnd)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ProfileEnd {
	Rebooted,
	Restarted,
	ShutDown,
	Disconnected
}

impl ProfileEnd {
	const fn reason(self) -> &'static str {
		match self {
			Self::Rebooted => "the world rebooted",
			Self::Restarted => "the world restarted",
			Self::ShutDown => "the world shut down",
			Self::Disconnected => "the world rebooted or the debugger lost its connection"
		}
	}
}

#[derive(serde::Serialize)]
struct ProfileEndedEvent {
	reason: &'static str
}

impl Event for ProfileEndedEvent {
	const EVENT: &'static str = "auxtoolsProfileEnded";
}

impl Adapter {
	pub(super) fn profile(&mut self, args: ProfileArguments) -> Handled {
		match args.action.as_str() {
			"start" => {
				let procs = args.procs.iter().map(|proc| named_proc(proc)).collect();
				match self.request(&AuxRequest::Profile(aux::ProfileRequest::Start { procs }))? {
					AuxResponse::Profile(Ok(_)) => {
						self.profiling = Profiling::Running;
						Ok(Value::Null)
					}
					AuxResponse::Profile(Err(e)) => Err(e),
					other => Err(unexpected(other))
				}
			}
			"stop" => {
				if let Profiling::Ended(end) = self.profiling {
					self.profiling = Profiling::Off;
					return Err(format!("the profile was discarded when {}", end.reason()));
				}
				let report = profile::stop("stopped", Some(args.top), |request| self.request(&request))?;
				self.profiling = Profiling::Off;
				Ok(serde_json::json!({
					"seconds": report.seconds,
					"instructions": report.hits,
					"procs": report.procs.len(),
					"html": profile::html(&report)
				}))
			}
			other => Err(format!("unknown profile action '{}': expected start or stop", other))
		}
	}

	pub(super) const fn profile_stopped_with_the_world(&mut self) {
		self.profiling = Profiling::Off;
	}

	pub(super) fn profile_ended(&mut self, end: ProfileEnd) {
		if self.profiling == Profiling::Running {
			self.profiling = Profiling::Ended(end);
			self.out.event(ProfileEndedEvent { reason: end.reason() });
		}
	}
}
