use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LcovFile {
	pub lines: BTreeMap<u64, u64>,
	pub branches: BTreeMap<u64, Vec<Vec<Option<u64>>>>,
	pub branches_found: usize,
	pub branches_hit: usize
}

pub fn lcov_file(lcov: &str, file: &str) -> LcovFile {
	let record = lcov
		.split("end_of_record\n")
		.find(|record| record.lines().nth(1) == Some(format!("SF:{}", file).as_str()))
		.unwrap_or_else(|| panic!("no record of {} in:\n{}", file, lcov));
	let lines: BTreeMap<u64, u64> = record
		.lines()
		.filter_map(|line| line.strip_prefix("DA:"))
		.map(|pair| {
			let (line, hits) = pair.split_once(',').unwrap();
			(line.parse().unwrap(), hits.parse().unwrap())
		})
		.collect();

	let mut branches: BTreeMap<u64, Vec<Vec<Option<u64>>>> = BTreeMap::new();
	for entry in record.lines().filter_map(|line| line.strip_prefix("BRDA:")) {
		let mut parts = entry.split(',');
		let line: u64 = parts.next().unwrap().parse().unwrap();
		let block: usize = parts.next().unwrap().parse().unwrap();
		let branch: usize = parts.next().unwrap().parse().unwrap();
		let taken = match parts.next().unwrap() {
			"-" => None,
			count => Some(count.parse::<u64>().unwrap())
		};
		assert!(parts.next().is_none(), "unexpected trailing BRDA fields in {}", entry);
		let blocks = branches.entry(line).or_default();
		if blocks.len() <= block {
			assert_eq!(blocks.len(), block, "non-consecutive block {} on line {}:\n{}", block, line, record);
			blocks.push(vec![]);
		}
		assert_eq!(
			blocks[block].len(),
			branch,
			"non-consecutive branch {} in block {} on line {}:\n{}",
			branch,
			block,
			line,
			record
		);
		blocks[block].push(taken);
	}

	let branches_found: usize = branches.values().flat_map(|blocks| blocks.iter()).map(Vec::len).sum();
	let branches_hit: usize = branches
		.values()
		.flat_map(|blocks| blocks.iter())
		.flat_map(|hits| hits.iter())
		.filter(|taken| taken.is_some_and(|count| count != 0))
		.count();
	let ran = lines.values().filter(|hits| **hits != 0).count();
	assert!(
		record.ends_with(&format!("BRF:{}\nBRH:{}\nLF:{}\nLH:{}\n", branches_found, branches_hit, lines.len(), ran)),
		"unexpected totals in the record of {}:\n{}",
		file,
		record
	);
	LcovFile {
		lines,
		branches,
		branches_found,
		branches_hit
	}
}

pub fn hits_in(lcov: &str, file: &str) -> BTreeMap<u64, u64> {
	lcov_file(lcov, file).lines
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoberturaSummary {
	pub lines_covered: usize,
	pub lines_valid: usize,
	pub branches_covered: usize,
	pub branches_valid: usize,
	pub branch_rate: String
}

fn attr<'a>(tag: &'a str, name: &str) -> &'a str {
	let needle = format!("{}=\"", name);
	let rest = tag
		.split_once(&needle)
		.unwrap_or_else(|| panic!("missing attribute {} in {}", name, tag))
		.1;
	rest.split_once('"')
		.unwrap_or_else(|| panic!("unterminated attribute {} in {}", name, tag))
		.0
}

pub fn cobertura_summary(xml: &str) -> CoberturaSummary {
	let root = xml
		.lines()
		.find(|line| line.trim_start().starts_with("<coverage "))
		.unwrap_or_else(|| panic!("no <coverage> element in:\n{}", xml));
	CoberturaSummary {
		lines_covered: attr(root, "lines-covered").parse().unwrap(),
		lines_valid: attr(root, "lines-valid").parse().unwrap(),
		branches_covered: attr(root, "branches-covered").parse().unwrap(),
		branches_valid: attr(root, "branches-valid").parse().unwrap(),
		branch_rate: attr(root, "branch-rate").to_owned()
	}
}

pub fn cobertura_line_branch(xml: &str, file: &str, line: u64) -> Option<(usize, usize)> {
	let class_prefix = format!("filename=\"{}\"", file);
	let mut in_class = false;
	let needle = format!("<line number=\"{}\" ", line);
	for row in xml.lines().map(str::trim) {
		if row.starts_with("<class ") {
			in_class = row.contains(&class_prefix);
			continue;
		}
		if row == "</class>" {
			in_class = false;
			continue;
		}
		if !in_class || !row.starts_with(&needle) {
			continue;
		}
		if !row.contains("branch=\"true\"") {
			return None;
		}
		let coverage = attr(row, "condition-coverage");
		let (_, counts) = coverage
			.split_once('(')
			.unwrap_or_else(|| panic!("unexpected condition-coverage {:?} in {}", coverage, row));
		let (covered, valid) = counts
			.strip_suffix(')')
			.and_then(|pair| pair.split_once('/'))
			.unwrap_or_else(|| panic!("unexpected condition-coverage {:?} in {}", coverage, row));
		return Some((covered.parse().unwrap(), valid.parse().unwrap()));
	}
	panic!("line {} of {} not found in Cobertura XML:\n{}", line, file, xml);
}
