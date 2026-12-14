use std::{collections::BTreeMap, fmt::Write, path::Path};

use auxtools_protocol::{Coverage, ProcRef};

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Report {
	pub files: BTreeMap<String, FileReport>
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct FileReport {
	pub lines: BTreeMap<u32, u64>,
	pub branches: BTreeMap<BranchKey, Vec<u64>>
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BranchKey {
	pub line: u32,
	pub proc: ProcRef,
	pub decision: u32,
	pub branches: usize
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
	pub lines: usize,
	pub covered: usize,
	pub branches: usize,
	pub branches_covered: usize
}

fn percent(covered: usize, total: usize) -> f64 {
	match total {
		0 => 0.0,
		total => covered as f64 * 100.0 / total as f64
	}
}

fn rate(covered: usize, total: usize) -> String {
	match total {
		0 => "0".to_owned(),
		total => format!("{:.4}", covered as f64 / total as f64)
	}
}

impl Count {
	const ZERO: Self = Self {
		lines: 0,
		covered: 0,
		branches: 0,
		branches_covered: 0
	};

	fn of(file: &FileReport) -> Self {
		let mut branches = 0;
		let mut branches_covered = 0;
		for hits in file.branches.values() {
			branches += hits.len();
			branches_covered += hits.iter().filter(|&&count| count != 0).count();
		}
		Self {
			lines: file.lines.len(),
			covered: file.lines.values().filter(|hits| **hits != 0).count(),
			branches,
			branches_covered
		}
	}

	const fn add(self, other: Self) -> Self {
		Self {
			lines: self.lines + other.lines,
			covered: self.covered + other.covered,
			branches: self.branches + other.branches,
			branches_covered: self.branches_covered + other.branches_covered
		}
	}

	pub fn percent(self) -> f64 {
		percent(self.covered, self.lines)
	}

	pub fn branch_percent(self) -> f64 {
		percent(self.branches_covered, self.branches)
	}

	fn line_rate(self) -> String {
		rate(self.covered, self.lines)
	}

	fn branch_rate(self) -> String {
		rate(self.branches_covered, self.branches)
	}
}

impl Report {
	pub fn add(&mut self, recorded: Coverage) {
		for file in recorded.files {
			let entry = self.files.entry(file.file.replace('\\', "/")).or_default();
			for line in file.lines {
				let hits = entry.lines.entry(line.line).or_default();
				*hits = hits.saturating_add(line.hits);
			}
			for branch in file.branches {
				if branch.hits.len() < 2 {
					continue;
				}
				let key = BranchKey {
					line: branch.line,
					proc: branch.proc,
					decision: branch.decision,
					branches: branch.hits.len()
				};
				match entry.branches.get_mut(&key) {
					Some(existing) => {
						for (total, added) in existing.iter_mut().zip(branch.hits) {
							*total = total.saturating_add(added);
						}
					}
					None => {
						entry.branches.insert(key, branch.hits);
					}
				}
			}
		}
	}

	pub fn counts(&self) -> impl Iterator<Item = (&str, Count)> {
		self.files.iter().map(|(file, report)| (file.as_str(), Count::of(report)))
	}

	pub fn total(&self) -> Count {
		self.counts().fold(Count::ZERO, |total, (_, file)| total.add(file))
	}

	pub fn summary(&self) -> String {
		let total = self.total();
		format!(
			"{} of {} lines covered ({:.1}%), {} of {} branches covered ({:.1}%) in {} of {} files",
			total.covered,
			total.lines,
			total.percent(),
			total.branches_covered,
			total.branches,
			total.branch_percent(),
			self.counts().filter(|(_, file)| file.covered != 0).count(),
			self.files.len()
		)
	}

	pub fn lcov(&self) -> String {
		let mut text = String::new();
		for (file, report) in &self.files {
			let _ = writeln!(text, "TN:\nSF:{}", file);
			for (line, hits) in &report.lines {
				let _ = writeln!(text, "DA:{},{}", line, hits);
			}
			let mut last_line = None;
			let mut block = 0u32;
			for (key, hits) in &report.branches {
				if last_line == Some(key.line) {
					block += 1;
				} else {
					last_line = Some(key.line);
					block = 0;
				}
				let evaluated = hits.iter().any(|&count| count != 0);
				for (branch, &count) in hits.iter().enumerate() {
					if evaluated {
						let _ = writeln!(text, "BRDA:{},{},{},{}", key.line, block, branch, count);
					} else {
						let _ = writeln!(text, "BRDA:{},{},{},-", key.line, block, branch);
					}
				}
			}
			let count = Count::of(report);
			let _ = writeln!(
				text,
				"BRF:{}\nBRH:{}\nLF:{}\nLH:{}\nend_of_record",
				count.branches, count.branches_covered, count.lines, count.covered
			);
		}
		text
	}

	pub fn cobertura(&self, timestamp: u64) -> String {
		let mut packages: BTreeMap<&str, Vec<(&str, &str, &FileReport)>> = BTreeMap::new();
		for (file, report) in &self.files {
			let (directory, name) = file.rsplit_once('/').unwrap_or(("", file));
			packages.entry(directory).or_default().push((name, file, report));
		}

		let total = self.total();
		let mut text = String::new();
		let _ = writeln!(
			text,
			"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE coverage SYSTEM \"http://cobertura.sourceforge.net/xml/coverage-04.dtd\">\n<coverage \
			 line-rate=\"{}\" branch-rate=\"{}\" lines-covered=\"{}\" lines-valid=\"{}\" branches-covered=\"{}\" branches-valid=\"{}\" complexity=\"0\" \
			 version=\"auxtools {}\" timestamp=\"{}\">\n\t<sources>\n\t\t<source>.</source>\n\t</sources>\n\t<packages>",
			total.line_rate(),
			total.branch_rate(),
			total.covered,
			total.lines,
			total.branches_covered,
			total.branches,
			env!("CARGO_PKG_VERSION"),
			timestamp
		);
		for (directory, files) in packages {
			let count = files.iter().fold(Count::ZERO, |count, (.., report)| count.add(Count::of(report)));
			let _ = writeln!(
				text,
				"\t\t<package name=\"{}\" line-rate=\"{}\" branch-rate=\"{}\" complexity=\"0\">\n\t\t\t<classes>",
				xml(directory),
				count.line_rate(),
				count.branch_rate()
			);
			for (name, file, report) in files {
				let file_count = Count::of(report);
				let mut line_branches: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
				for (key, hits) in &report.branches {
					let entry = line_branches.entry(key.line).or_default();
					entry.0 += hits.iter().filter(|&&count| count != 0).count();
					entry.1 += hits.len();
				}
				let _ = writeln!(
					text,
					"\t\t\t\t<class name=\"{}\" filename=\"{}\" line-rate=\"{}\" branch-rate=\"{}\" \
					 complexity=\"0\">\n\t\t\t\t\t<methods/>\n\t\t\t\t\t<lines>",
					xml(name),
					xml(file),
					file_count.line_rate(),
					file_count.branch_rate()
				);
				for (&line, &hits) in &report.lines {
					match line_branches.get(&line) {
						Some(&(covered, valid)) if valid > 0 => {
							let percent = covered * 100 / valid;
							let _ = writeln!(
								text,
								"\t\t\t\t\t\t<line number=\"{}\" hits=\"{}\" branch=\"true\" condition-coverage=\"{}% ({}/{})\"/>",
								line, hits, percent, covered, valid
							);
						}
						_ => {
							let _ = writeln!(text, "\t\t\t\t\t\t<line number=\"{}\" hits=\"{}\"/>", line, hits);
						}
					}
				}
				text.push_str("\t\t\t\t\t</lines>\n\t\t\t\t</class>\n");
			}
			text.push_str("\t\t\t</classes>\n\t\t</package>\n");
		}
		text.push_str("\t</packages>\n</coverage>\n");
		text
	}

	pub fn write(&self, lcov: Option<&Path>, cobertura: Option<&Path>) -> Result<(), String> {
		let write = |file: &Path, text: String| std::fs::write(file, text).map_err(|e| format!("cannot write {}: {}", file.display(), e));
		if let Some(file) = lcov {
			write(file, self.lcov())?;
		}
		if let Some(file) = cobertura {
			let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
			write(file, self.cobertura(now.map_or(0, |now| now.as_secs())))?;
		}
		Ok(())
	}
}

fn xml(text: &str) -> String {
	let mut escaped = String::with_capacity(text.len());
	for c in text.chars() {
		match c {
			'&' => escaped.push_str("&amp;"),
			'<' => escaped.push_str("&lt;"),
			'>' => escaped.push_str("&gt;"),
			'"' => escaped.push_str("&quot;"),
			c => escaped.push(c)
		}
	}
	escaped
}

#[cfg(test)]
mod tests {
	use auxtools_protocol::{Coverage, CoveredBranch, CoveredFile, CoveredLine, ProcRef};

	use super::Report;

	fn branch(line: u32, path: &str, override_id: u32, decision: u32, hits: &[u64]) -> CoveredBranch {
		CoveredBranch {
			line,
			proc: ProcRef {
				path: path.to_owned(),
				override_id
			},
			decision,
			hits: hits.to_vec()
		}
	}

	fn recorded(files: &[(&str, &[(u32, u64)], Vec<CoveredBranch>)]) -> Coverage {
		Coverage {
			files: files
				.iter()
				.map(|(file, lines, branches)| CoveredFile {
					file: (*file).to_owned(),
					lines: lines.iter().map(|&(line, hits)| CoveredLine { line, hits }).collect(),
					branches: branches.clone()
				})
				.collect()
		}
	}

	fn report() -> Report {
		let mut report = Report::default();
		report.add(recorded(&[
			("code/a&b.dm", &[(3, 2), (4, 0), (9, 1)], vec![
				branch(3, "/proc/f", 0, 0, &[2, 0]),
				branch(3, "/proc/f", 0, 1, &[1, 1]),
				branch(9, "/proc/f", 0, 0, &[0, 0]),
			]),
			("main.dm", &[(1, 0)], vec![branch(1, "/proc/main", 0, 0, &[0, 0])])
		]));
		report.add(recorded(&[
			("code\\a&b.dm", &[(4, 5), (12, 0)], vec![
				branch(3, "/proc/f", 0, 0, &[0, 3]),
				branch(4, "/proc/g", 0, 0, &[5, 0]),
				branch(12, "/proc/never", 0, 0, &[0, 0]),
			]),
			("code/sub/c.dm", &[(7, 1)], vec![])
		]));
		report
	}

	#[test]
	fn recordings_of_one_run_add_up() {
		let report = report();
		assert_eq!(
			report.files["code/a&b.dm"]
				.lines
				.iter()
				.map(|(line, hits)| (*line, *hits))
				.collect::<Vec<_>>(),
			[(3, 2), (4, 5), (9, 1), (12, 0)]
		);
		assert_eq!(
			report.summary(),
			"4 of 6 lines covered (66.7%), 5 of 12 branches covered (41.7%) in 2 of 3 files"
		);
		assert_eq!(
			Report::default().summary(),
			"0 of 0 lines covered (0.0%), 0 of 0 branches covered (0.0%) in 0 of 0 files"
		);
	}

	#[test]
	fn an_lcov_tracefile_has_a_record_for_each_file() {
		let records = [
			[
				"TN:",
				"SF:code/a&b.dm",
				"DA:3,2",
				"DA:4,5",
				"DA:9,1",
				"DA:12,0",
				"BRDA:3,0,0,2",
				"BRDA:3,0,1,3",
				"BRDA:3,1,0,1",
				"BRDA:3,1,1,1",
				"BRDA:4,0,0,5",
				"BRDA:4,0,1,0",
				"BRDA:9,0,0,-",
				"BRDA:9,0,1,-",
				"BRDA:12,0,0,-",
				"BRDA:12,0,1,-",
				"BRF:10",
				"BRH:5",
				"LF:4",
				"LH:3",
				"end_of_record"
			]
			.as_slice(),
			["TN:", "SF:code/sub/c.dm", "DA:7,1", "BRF:0", "BRH:0", "LF:1", "LH:1", "end_of_record"].as_slice(),
			[
				"TN:",
				"SF:main.dm",
				"DA:1,0",
				"BRDA:1,0,0,-",
				"BRDA:1,0,1,-",
				"BRF:2",
				"BRH:0",
				"LF:1",
				"LH:0",
				"end_of_record"
			]
			.as_slice()
		];
		assert_eq!(report().lcov(), records.concat().join("\n") + "\n");
	}

	#[test]
	fn block_numbering_is_stable_across_merge_orders_and_saturates() {
		let first = recorded(&[("code\\same.dm", &[(10, u64::MAX)], vec![
			branch(10, "/proc/b", 0, 0, &[u64::MAX, 0]),
			branch(10, "/proc/a", 1, 0, &[0, 2]),
			branch(10, "/proc/a", 0, 1, &[1, 0]),
		])]);
		let second = recorded(&[("code/same.dm", &[(10, 5)], vec![
			branch(10, "/proc/a", 0, 0, &[3, 0]),
			branch(10, "/proc/b", 0, 0, &[10, 1]),
			branch(10, "/proc/a", 0, 1, &[0, 4]),
		])]);

		let mut forward = Report::default();
		forward.add(first.clone());
		forward.add(second.clone());

		let mut reverse = Report::default();
		reverse.add(second);
		reverse.add(first);

		assert_eq!(forward, reverse);
		assert_eq!(forward.lcov(), reverse.lcov());
		assert_eq!(forward.cobertura(1), reverse.cobertura(1));
		assert_eq!(
			forward.lcov(),
			[
				"TN:",
				"SF:code/same.dm",
				&format!("DA:10,{}", u64::MAX),
				"BRDA:10,0,0,3",
				"BRDA:10,0,1,0",
				"BRDA:10,1,0,1",
				"BRDA:10,1,1,4",
				"BRDA:10,2,0,0",
				"BRDA:10,2,1,2",
				&format!("BRDA:10,3,0,{}", u64::MAX),
				"BRDA:10,3,1,1",
				"BRF:8",
				"BRH:6",
				"LF:1",
				"LH:1",
				"end_of_record"
			]
			.join("\n")
				+ "\n"
		);
	}

	#[test]
	fn a_cobertura_report_has_a_package_for_each_directory() {
		let text = report().cobertura(17);
		let version = env!("CARGO_PKG_VERSION");
		assert!(
			text.contains(&format!(
				"<coverage line-rate=\"0.6667\" branch-rate=\"0.4167\" lines-covered=\"4\" lines-valid=\"6\" branches-covered=\"5\" \
				 branches-valid=\"12\" complexity=\"0\" version=\"auxtools {}\" timestamp=\"17\">",
				version
			)),
			"{}",
			text
		);
		let packages: Vec<&str> = text.lines().filter(|line| line.contains("<package ")).map(str::trim).collect();
		assert_eq!(packages, [
			"<package name=\"\" line-rate=\"0.0000\" branch-rate=\"0.0000\" complexity=\"0\">",
			"<package name=\"code\" line-rate=\"0.7500\" branch-rate=\"0.5000\" complexity=\"0\">",
			"<package name=\"code/sub\" line-rate=\"1.0000\" branch-rate=\"0\" complexity=\"0\">"
		]);
		assert!(
			text.contains("<class name=\"a&amp;b.dm\" filename=\"code/a&amp;b.dm\" line-rate=\"0.7500\" branch-rate=\"0.5000\" complexity=\"0\">")
				&& text.contains("\t\t\t\t\t\t<line number=\"3\" hits=\"2\" branch=\"true\" condition-coverage=\"100% (4/4)\"/>\n")
				&& text.contains("\t\t\t\t\t\t<line number=\"4\" hits=\"5\" branch=\"true\" condition-coverage=\"50% (1/2)\"/>\n")
				&& text.contains("\t\t\t\t\t\t<line number=\"9\" hits=\"1\" branch=\"true\" condition-coverage=\"0% (0/2)\"/>\n")
				&& text.contains("\t\t\t\t\t\t<line number=\"7\" hits=\"1\"/>\n")
				&& text.ends_with("\t</packages>\n</coverage>\n"),
			"{}",
			text
		);
		assert_eq!(text.matches("<line ").count(), 6);
	}

	#[test]
	fn branch_free_reports_keep_zero_branch_rates_and_plain_lines() {
		let mut report = Report::default();
		report.add(recorded(&[("plain.dm", &[(1, 3), (2, 0)], vec![])]));
		assert_eq!(
			report.lcov(),
			[
				"TN:",
				"SF:plain.dm",
				"DA:1,3",
				"DA:2,0",
				"BRF:0",
				"BRH:0",
				"LF:2",
				"LH:1",
				"end_of_record"
			]
			.join("\n")
				+ "\n"
		);
		let xml = report.cobertura(9);
		assert!(
			xml.contains("branch-rate=\"0\" lines-covered=\"1\" lines-valid=\"2\" branches-covered=\"0\" branches-valid=\"0\"")
				&& xml.contains("<package name=\"\" line-rate=\"0.5000\" branch-rate=\"0\" complexity=\"0\">")
				&& xml.contains("<class name=\"plain.dm\" filename=\"plain.dm\" line-rate=\"0.5000\" branch-rate=\"0\" complexity=\"0\">")
				&& !xml.contains("branch=\"true\""),
			"{}",
			xml
		);
	}
}
