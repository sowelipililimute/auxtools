use byond_scan::{
	parse_mask, Anchor, Extract, Module, OperandSelect, Recipe, RegMemDispSelect, Register, ResolvedRecipe, Signature, SignatureTreatment,
	VersionRange
};

use super::{
	branch_target,
	builds::{since, until, FIRST_515, FIRST_516, LINUX_CALLS_REACH_DETOUR, LINUX_FRAMELESS, TYPEPATHS, TYPEPATH_NONE_CHECK},
	module_slice, read_u32
};

const SINCE_516: VersionRange = since(FIRST_516);
const CALLS_REACH_DETOUR: VersionRange = since(LINUX_CALLS_REACH_DETOUR);
const SINCE_515_1644: VersionRange = since(LINUX_FRAMELESS);
const LATE_515: VersionRange = until(LINUX_FRAMELESS, FIRST_516);
const EARLY_515: VersionRange = until(FIRST_515, LINUX_FRAMELESS);
const EVERY_BUILD: VersionRange = since(FIRST_515);

const GLOBAL_VARS_SIG: &str = "89 1D ?? ?? ?? ?? 57 E8 ?? ?? ?? ?? 83 C4 10 85 FF 74 08 85 C0 0F 84 ?? ?? ?? ?? 83 EC 0C C1 E3 02 A3 ?? ?? ?? ?? 53 \
                               E8 ?? ?? ?? ?? 83 C4 10 85 DB 74 08 85 C0 0F 84 ?? ?? ?? ?? A3 ?? ?? ?? ??";

const SUSPENDED_SIG: &str = "55 57 89 C7 56 53 83 EC ?? 8B 0D ?? ?? ?? ?? 80 48 04 04 8B A8 ?? 00 00 00 A1 ?? ?? ?? ?? 89 4C 24 ?? 8B 35 ?? ?? ?? ??";

const RUNTIME_SIG: &str =
	"55 89 E5 56 53 83 EC ?? 8B 15 ?? ?? ?? ?? 85 D2 0F 84 ?? ?? ?? ?? 0F B6 42 6F 3C 01 76 ?? 31 C9 84 C0 C7 42 10 ?? ?? ?? ?? 0F 94 C3";

const RUNTIME_SIG_515: &str = "55 89 E5 56 53 83 EC 30 8B 15 ?? ?? ?? ?? 85 D2 0F 84 ?? ?? ?? ?? 0F B6 42 6D";

const PROCDEF_ACCESSOR_SIG: &str = "8B 44 24 04 39 05 ?? ?? ?? ?? 76 ?? 6B C0 ?? 03 05 ?? ?? ?? ?? C3";
const STRING_ACCESSOR_SIG: &str = "56 53 83 EC 14 8B 44 24 20 39 05 ?? ?? ?? ?? 76 ?? 8B 15 ?? ?? ?? ?? 8B 04 82";

const ALIST_SIG: &str =
	"8B 54 24 04 8B 4C 24 08 80 FA 0F 74 ?? 31 C0 80 FA 55 75 ?? 3B 0D ?? ?? ?? ?? 73 ?? A1 ?? ?? ?? ?? 8B 04 88 85 C0 74 ?? 8B 00 C3";

const TYPE_MAP_ACCESSOR: &str = "8B 54 24 04 31 C0 39 15 ?? ?? ?? ?? 72 08 A1 ?? ?? ?? ?? 8D 04 D0 C3";

const TYPE_LOADER: &str = "69 FB 94 00 00 00 83 EC 0C 89 1D ?? ?? ?? ?? 57 E8 ?? ?? ?? ?? 83 C4 10 85 FF 74 08 85 C0 0F 84 ?? ?? ?? ?? 83 EC 0C 8D \
                           3C 9D 00 00 00 00 A3 ?? ?? ?? ?? 57 89 BD ?? ?? ?? ?? E8 ?? ?? ?? ?? 83 C4 10 85 FF 0F 95 85 ?? ?? ?? ?? 0F B6 8D ?? ?? \
                           ?? ?? 85 C0 75 08 84 C9 0F 85 ?? ?? ?? ?? 83 EC 0C 8D 3C DD 00 00 00 00 A3 ?? ?? ?? ?? 57 E8 ?? ?? ?? ?? 83 C4 10 85 FF \
                           74 08 85 C0 0F 84 ?? ?? ?? ?? 83 EC 0C FF B5 ?? ?? ?? ?? A3 ?? ?? ?? ?? E8 ?? ?? ?? ?? 83 C4 10 85 C0 75 ?? 80 BD ?? ?? \
                           ?? ?? 00 0F 85 ?? ?? ?? ?? A3 ?? ?? ?? ??";

const IN_LIST_LOADER: &str = "83 EC 0C 8D 1C 85 00 00 00 00 A3 ?? ?? ?? ?? 53 E8 ?? ?? ?? ?? 83 C4 10 85 DB 74 08 85 C0 0F 84 ?? ?? ?? ?? A3 ?? ?? \
                              ?? ?? 31 DB EB ?? 83 EC 0C 56 E8 ?? ?? ?? ?? 83 C4 10 8B 15 ?? ?? ?? ?? 89 04 9A";

const MOB_LOADER: &str = "89 C7 83 C4 10 89 FB 83 EC 0C 89 3D ?? ?? ?? ?? C1 E3 04 53 E8 ?? ?? ?? ?? 83 C4 10 85 DB 74 08 85 C0 0F 84 ?? ?? ?? ?? \
                          A3 ?? ?? ?? ?? 31 DB 85 FF 74 ?? 89 D8 83 EC 08 C1 E0 04 03 05";

const INSTANCE_LOADER: &str = "6B D8 0C 83 EC 0C A3 ?? ?? ?? ?? 53 E8 ?? ?? ?? ?? 83 C4 10 85 DB 74 08 85 C0 0F 84 ?? ?? ?? ?? A3 ?? ?? ?? ?? 31 DB \
                               EB ?? 6B C3 0C 03 05 ?? ?? ?? ?? 57 57 56 50 E8";

const TYPE_LOADER_EARLY: &str = "A3 ?? ?? ?? ?? 69 F0 ?? 00 00 00 89 34 24 E8 ?? ?? ?? ?? 85 F6 0F 85 ?? ?? ?? ?? 8B 35 ?? ?? ?? ?? A3 ?? ?? ?? ?? \
                                 C1 E6 02 89 34 24 E8 ?? ?? ?? ?? 85 C0 0F 84 ?? ?? ?? ?? 8B 35 ?? ?? ?? ?? A3 ?? ?? ?? ?? C1 E6 03 89 34 24 E8 ?? \
                                 ?? ?? ?? 85 C0 0F 84 ?? ?? ?? ?? 8B 35 ?? ?? ?? ?? A3 ?? ?? ?? ?? C1 E6 02 89 34 24 E8 ?? ?? ?? ?? 85 C0 0F 84 ?? \
                                 ?? ?? ?? 8B 15 ?? ?? ?? ?? A3 ?? ?? ?? ??";

const VAR_LOADER_EARLY: &str =
	"A3 ?? ?? ?? ?? 8D 34 C5 00 00 00 00 89 34 24 E8 ?? ?? ?? ?? 85 F6 0F 85 ?? ?? ?? ?? 8B 35 ?? ?? ?? ?? A3 ?? ?? ?? ?? C1 E6 02";
const IN_LIST_LOADER_EARLY: &str =
	"A3 ?? ?? ?? ?? C1 E0 02 31 F6 89 04 24 E8 ?? ?? ?? ?? A3 ?? ?? ?? ?? EB ?? 89 1C 24 E8 ?? ?? ?? ?? 8B 15 ?? ?? ?? ?? 89 04 B2";
const MOB_LOADER_EARLY: &str = "A3 ?? ?? ?? ?? 89 C6 C1 E6 04 89 34 24 E8 ?? ?? ?? ?? 85 F6 0F 85 ?? ?? ?? ?? 8B 3D ?? ?? ?? ?? A3 ?? ?? ?? ??";

const INSTANCE_LOADER_EARLY: &str = "A3 ?? ?? ?? ?? 6B C0 0C 31 FF 31 F6 89 04 24 E8 ?? ?? ?? ?? A3 ?? ?? ?? ?? EB ?? A1 ?? ?? ?? ?? 83 C6 01";

const APPEARANCE_SEND_EARLY: &str =
	"55 0F B7 C0 89 E5 57 56 53 89 D3 81 EC 2C 09 00 00 89 04 24 89 8D 74 F7 FF FF 89 85 4C F7 FF FF E8 ?? ?? ?? ?? 85 C0 89";

const APPEARANCE_SEND: &str =
	"55 0F B7 C0 89 E5 57 56 89 CE 53 89 D3 81 EC F8 04 00 00 89 85 30 FB FF FF 50 E8 ?? ?? ?? ?? 83 C4 10 89 85 24 FB FF FF";

const APPEARANCE_COMPARE_EARLY: &str =
	"55 89 E5 83 EC 28 89 75 F8 8B 75 08 89 5D F4 8B 5D 0C 89 7D FC 8B 46 1C 2B 43 1C 75 08 8B 46 30 2B 43 30 74 13 8B 5D F4";

const APPEARANCE_COMPARE: &str =
	"55 57 56 53 83 EC 1C 8B 74 24 30 8B 5C 24 34 8B 46 1C 2B 43 1C 75 42 8B 46 30 2B 43 30 75 3A 8B 46 34 2B 43 34 75 32 0F";

const APPEARANCE_BOUNDS_EARLY: &str =
	"55 89 E5 83 EC 38 89 5D F4 8B 5D 08 8D 45 D8 89 04 24 89 75 F8 89 7D FC C7 44 24 0C 00 00 00 00 C7 44 24 08 FF FF 00 00";

const APPEARANCE_BOUNDS: &str =
	"55 57 56 53 83 EC 1C 8B 5C 24 30 89 E0 6A 00 68 FF FF 00 00 53 50 E8 ?? ?? ?? ?? 8B 4C 24 0C 89 8B ?? 00 00 00 8B 54 24";

const APPEARANCE_GET_EARLY: &str = "8B 0D ?? ?? ?? ?? 31 C0 55 89 E5 8B 55 08 39 51 44 76 06 8B 41 40 8B 04 90 5D C3";

const APPEARANCE_GET: &str = "8B 0D ?? ?? ?? ?? 8B 54 24 04 31 C0 39 51 44 76 06 8B 41 40 8B 04 90 C3";

const APPEARANCE_INSTALL_EARLY: &str =
	"8D 73 ?? 89 44 24 04 89 34 24 E8 ?? ?? ?? ?? 80 7D ?? 00 89 C2 74 ?? 85 C0 0F 84 ?? ?? ?? ?? 8B 78 ?? 81 FF FF FF 00 00";

const APPEARANCE_INSTALL: &str =
	"55 89 E5 57 56 8D 85 ?? FE FF FF 53 81 EC 10 01 00 00 8B 75 08 50 8D 7E ?? FF 75 0C 57 E8 ?? ?? ?? ?? 83 C4 10 80 BD ?? FE FF FF 00";

const APPEARANCE_INSTALL_TABLE: &str = "8B 40 ?? 89 85 F4 FE FF FF 8B 7E ?? 3B BD F4 FE FF FF 76 ?? 8B 46 ?? 8B 95 F4 FE FF FF 89 1C 90";

const APPEARANCE_POINTERS_EARLY: &str = "0F BE 43 52 0F BE 56 52 29 C2 89 D0 0F 85 ?? ?? ?? ?? 0F BE 43 53 0F BE 56 53 29 C2 89 D0 0F 85 ?? ?? ?? ??";

const APPEARANCE_POINTERS: &str = "0F BE 46 52 0F BE 53 52 29 D0 0F 85 ?? ?? ?? ?? 0F BE 46 53 0F BE 53 53 29 D0 0F 85 ?? ?? ?? ??";

const APPEARANCE_REBALANCE_ALLOC_EARLY: &str =
	"C7 04 24 E8 00 00 00 E8 ?? ?? ?? ?? 89 45 ?? 89 C3 89 04 24 E8 ?? ?? ?? ?? 8B 45 ?? 89 46 1C E9 ?? ?? ?? ??";

const APPEARANCE_REBALANCE_ALLOC_515: &str = "83 EC 0C 68 E8 00 00 00 E8 ?? ?? ?? ?? 89 04 24 89 C6 E8 ?? ?? ?? ?? 89 73 1C 83 C4 10 E9 ?? ?? ?? ??";

const APPEARANCE_REBALANCE_ALLOC: &str = "83 EC 0C 68 EC 00 00 00 E8 ?? ?? ?? ?? 89 04 24 89 C6 E8 ?? ?? ?? ?? 89 73 1C 83 C4 10 E9 ?? ?? ?? ??";

const APPEARANCE_REBALANCE_PROLOGUE_EARLY: &str = "55 89 E5 57 56 53 83 EC 2C 8B 75 08 8B 7D 0C 8B 5E 1C 85 DB 0F 84";

const APPEARANCE_REBALANCE_PROLOGUE: &str = "55 89 E5 57 56 53 83 EC 0C 8B 5D 08 8B 7D 0C 8B 73 1C 85 F6 0F 84";

const APPEARANCE_REBALANCE_REWIND: usize = 0x480;

const APPEARANCE_TREE_UNLINK_EARLY: &str =
	"55 89 E5 57 56 53 83 EC 04 8B 45 0C 85 C0 0F 84 ?? ?? ?? ?? ?? ?? ?? ?? 8B 10 85 D2 0F 84 ?? ?? ?? ?? 8B 48 04 85 C9 0F 84";

const APPEARANCE_TREE_UNLINK: &str = "55 57 56 53 83 EC 04 8B 4C 24 1C 8B 74 24 18 85 C9 0F 84 ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? ?? 8B 11 8B 41 \
                                      04 85 D2 0F 84 ?? ?? ?? ?? 85 C0 0F 84";

const APPEARANCE_RETAIN_EARLY: &str = "55 89 E5 57 56 53 83 EC 1C 8B 5D 08 81 FB FF FF 00 00 74 34 C7 04 24 ?? ?? ?? ?? E8 ?? ?? ?? ?? 84 C0 75 2C \
                                       A1 ?? ?? ?? ?? 65 8B 00 85 C0 0F 84 ?? ?? ?? ?? 89 5C 24 08 C7 44 24 04 ?? ?? ?? ?? 89 04 24 E8 ?? ?? ?? ?? \
                                       83 C4 1C 5B 5E 5F 5D C3 A1 ?? ?? ?? ?? 3B 58 44 73 EE 8B 40 40 8B 34 98 85 F6 74 E4 8B 86 ?? 00 00 00 8D 50 \
                                       01";

const APPEARANCE_RELEASE_EARLY: &str = "55 89 E5 83 EC 38 89 5D F4 8B 5D 08 89 75 F8 89 7D FC 81 FB FF FF 00 00 74 34 C7 04 24 ?? ?? ?? ?? E8 ?? ?? \
                                        ?? ?? 84 C0 75 36 A1 ?? ?? ?? ?? 65 8B 00 85 C0 0F 84 ?? ?? ?? ?? 89 5C 24 08 C7 44 24 04 ?? ?? ?? ?? 89 04 \
                                        24 E8 ?? ?? ?? ?? 8B 5D F4 8B 75 F8 8B 7D FC 89 EC 5D C3 ?? ?? ?? ?? ?? A1 ?? ?? ?? ?? 3B 58 44 73 E4 8B 40 \
                                        40 8B 34 98 85 F6 74 DA 8B 86 ?? 00 00 00 83 E8 01";

const APPEARANCE_RELEASE_BODY_EARLY: &str = "A1 ?? ?? ?? ?? 3B 58 44 73 E4 8B 40 40 8B 34 98 85 F6 74 DA 8B 86 ?? 00 00 00 83 E8 01";

const APPEARANCE_RETAIN_IMM: &str =
	"8B 15 ?? ?? ?? ?? 39 42 44 76 ?? 53 83 EC 08 8B 52 40 8B 1C 82 85 DB 74 ?? 8B 83 ?? 00 00 00 8D 50 01 89 93 ?? 00 00 00 85 C0 74 ??";

const APPEARANCE_RELEASE_IMM: &str =
	"55 57 56 89 C6 53 83 EC 1C A1 ?? ?? ?? ?? 39 70 44 76 13 8B 40 40 8B 1C B0 85 DB 74 09 83 AB ?? 00 00 00 01 74 0A";

const APPEARANCE_RELEASE_EXTRA_EARLY: &str = "8B 86 ?? 00 00 00 C7 86 ?? 00 00 00 FF FF 00 00 89 04 24 E8 ?? ?? ?? ?? 8B 86 ?? 00 00 00 C7 86 ?? 00 \
                                              00 00 FF FF 00 00 89 04 24 E8 ?? ?? ?? ?? 8B 86 ?? 00 00 00 C7 86 ?? 00 00 00 FF FF 00 00 89 04 24 E8 \
                                              ?? ?? ?? ??";

const APPEARANCE_RELEASE_EXTRA: &str = "8B 83 ?? 00 00 00 C7 83 ?? 00 00 00 FF FF 00 00 89 04 24 E8 ?? ?? ?? ?? 8B 83 ?? 00 00 00 C7 83 ?? 00 00 00 \
                                        FF FF 00 00 89 04 24 E8 ?? ?? ?? ?? 8B 83 ?? 00 00 00 C7 83 ?? 00 00 00 FF FF 00 00 89 04 24 E8 ?? ?? ?? ??";

const APPEARANCE_SET_EARLY: &str = "55 89 E5 83 EC 38 3C 54 89 5D F4 89 CB 89 75 F8 89 D6 89 7D FC 89 C7 76 27 0F B6 C0";

const APPEARANCE_SET: &str = "55 57 56 53 89 C3 83 EC 1C 3C 54 77 13 0F B6 C0 89 D6 89 CF FF 24 85";

const APPEARANCE_TURF_GC_EARLY: &str = "55 89 E5 56 53 83 EC 10 80 7D 08 00 74 2A 8B 15 ?? ?? ?? ?? 81 FA FE FF FF 00";

const APPEARANCE_TURF_GC: &str = "57 56 53 80 7C 24 10 00 0F 84 ?? ?? ?? ?? 8B 1D ?? ?? ?? ?? A1 ?? ?? ?? ?? 81 FB FE FF FF 00";

const APPEARANCE_MISC_RELEASE_EARLY: &str = "55 89 E5 57 56 53 83 EC 3C 8B 45 08 3B 05 ?? ?? ?? ?? 0F 83 ?? ?? ?? ?? 89 C2 A1 ?? ?? ?? ?? 8B 1C 90 \
                                             85 DB 0F 84 ?? ?? ?? ?? 8B 43 04 83 E8 01 85 C0 89 43 04";

const APPEARANCE_MISC_RELEASE: &str =
	"55 57 56 53 83 EC 1C A1 ?? ?? ?? ?? 39 44 24 30 0F 83 ?? ?? ?? ?? A1 ?? ?? ?? ?? 8B 54 24 30 8B 2C 90 85 ED 0F 84 ?? ?? ?? ?? 83 6D 04 01";

const DISPATCH_MASK_EARLY_515: &str = "0F B7 57 14 8B 47 10 0F B7 DA 8B 0C 98 81 F9 ?? 01 00 00 77 ?? FF 24 8D ?? ?? ?? ??";
const DISPATCH_MASK_515: &str = "0F B7 46 14 8B 56 10 8D 3C 85 00 00 00 00 66 89 85 ?? ?? ?? ?? 89 85 ?? ?? ?? ?? 8D 04 3A 8B 18 81 FB ?? 01 00 00 \
                                 0F 87 ?? ?? ?? ?? FF 24 9D ?? ?? ?? ??";
const DISPATCH_MASK: &str = "0F B7 46 ?? 8B 56 ?? 66 89 85 ?? ?? ?? ?? 89 85 ?? ?? ?? ?? C1 E0 02 89 85 ?? ?? ?? ?? 01 D0 8B 18 81 FB ?? 01 00 00 \
                             0F 87 ?? ?? ?? ?? FF 24 9D ?? ?? ?? ??";

const SKIN_EARLY: &str = "C7 44 24 04 AF 00 00 00 89 1C 24 E8 ?? ?? ?? ?? 89 B5 ?? ?? ?? ?? 89 34 24 E8 ?? ?? ?? ?? 85 C0 89 C7 74 ?? A1 ?? ?? ?? \
                          ?? 8B 40 0C 8B 50 ?? 81 FA FF FF 00 00";
const SKIN: &str =
	"68 AF 00 00 00 53 0F B7 FF E8 ?? ?? ?? ?? 89 3C 24 E8 ?? ?? ?? ?? 89 C6 83 C4 10 85 C0 74 ?? A1 ?? ?? ?? ?? 8B 40 0C 8B 50 ?? 81 FA FF FF 00 00";
const SCRIPT_EARLY: &str = "55 89 E5 57 56 53 81 EC ?? ?? ?? ?? 0F B7 45 08 8D 95 ?? ?? ?? ?? 89 14 24 C7 44 24 04 8D 00 00 00 66 89 85 ?? ?? ?? ?? \
                            E8 ?? ?? ?? ?? 8B 15 ?? ?? ?? ?? 8B 42 0C 66 83 78 ?? 00 0F 84";
const SCRIPT: &str = "55 89 E5 57 56 8D BD ?? ?? ?? ?? 53 81 EC ?? ?? ?? ?? 8B 45 08 68 8D 00 00 00 57 89 85 ?? ?? ?? ?? E8 ?? ?? ?? ?? A1 ?? ?? ?? \
                      ?? 83 C4 10 8B 40 0C 66 83 78 ?? 00 0F 84";

const GUEST_KEY_EARLY: &str =
	"8B 95 ?? ?? ?? ?? 8D 4D ?? C7 44 24 04 ?? ?? ?? ?? 89 0C 24 89 54 24 08 E8 ?? ?? ?? ?? 8D 7D ?? 89 3C 24 E8 ?? ?? ?? ?? 8B 45 ??";
const GUEST_KEY: &str =
	"FF B5 ?? ?? ?? ?? 68 ?? ?? ?? ?? 50 E8 ?? ?? ?? ?? 8D 85 ?? ?? ?? ?? 89 04 24 E8 ?? ?? ?? ?? 8B 85 ?? ?? ?? ?? 89 85 ?? ?? ?? ??";

pub(super) const RECIPES: &[Recipe] = &[
	Recipe {
		name: "get_proc_array_entry",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, PROCDEF_ACCESSOR_SIG),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_string_table_entry",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, STRING_ACCESSOR_SIG),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_string_id",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 57 56 89 CE 53 89 D3 83 EC ?? 8B 54 24 ?? 88 54 24 ?? 85 C0 0F 84 ?? ?? ?? ?? 89 44 24 ?? 84 DB 0F 88 ?? ?? ?? ?? 88 5C 24 ?? 80 FB \
			 01 0F 84 ?? ?? ?? ?? 89 F0 84 C0"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "call_proc_by_id",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 31 C0 57 56 53 81 EC ?? ?? ?? ?? F3 0F 7E 8C 24 ?? ?? ?? ?? 8B 8C 24 ?? ?? ?? ?? 8A 84 24 ?? ?? ?? ?? 8B 9C 24 ?? ?? ?? ?? F3 0F 7E \
			 84 24"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "call_datum_proc_by_name",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 31 C9 89 E5 57 56 8D 45 ?? 53 83 EC ?? F3 0F 7E 45 0C 8B 5D 14 C6 45 ?? 00 8B 55 18 8B 75 08 6A 00 66 0F D6 45 ?? 0F B6 FB 66 0F 7E \
			 45 ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "resolve_proc_by_name",
		versions: CALLS_REACH_DETOUR,
		anchor: Anchor::From("call_datum_proc_by_name"),
		hops: &[0],
		extract: Extract::Entry
	},
	Recipe {
		name: "call_parent_handler",
		versions: CALLS_REACH_DETOUR,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 57 89 C7 56 89 D6 53 89 CB 81 EC ?? ?? 00 00 C6 44 24 ?? 00 FF 32 E8"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_variable",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC ?? F3 0F 7E 4D 0C 8B 75 08 8B 5D 14 66 0F 6F C1 66 0F 7E CA 66 0F 73 D0 20 0F B6 C2 66 0F 7E 45 ?? 3C 58 77 ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "set_variable",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC ?? F3 0F 7E 55 08 8B 7D 10 66 0F 6F C2 66 0F 7E D2 66 0F 73 D0 20 89 D3 66 0F 7E C6 F3 0F 7E 45 14 89 75 ?? 66 \
			 0F 6F C8"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "inc_ref_count",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 56 53 83 EC ?? F3 0F 7E 4D 08 66 0F 6F C1 66 0F 7E C9 66 0F 73 D0 20 66 0F 7E C0 80 F9 4A 77 ?? 0F B6 C9 FF 24 8D ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "dec_ref_count",
		versions: SINCE_516,
		anchor: Anchor::Export(c"ByondValue_DecRef"),
		hops: &[4],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_assoc_element",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC ?? F3 0F 7E 4D 0C 8B 7D 08 66 0F 6F C1 66 0F 7E C8 66 0F 7E 4D ?? 66 0F 73 D0 20 66 0F 7E 45 ?? 3C 3C 0F 84 ?? \
			 ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "set_assoc_element",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::OffsetByCall,
			"E8 ?? ?? ?? ?? 83 C4 20 E9 ?? ?? ?? ?? ?? ?? ?? ?? 31 C9 EB ?? D9 43 04 BA 01 00 00 00"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "create_list",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 57 56 53 83 EC ?? A1 ?? ?? ?? ?? 8B 7C 24 ?? 85 C0 0F 84 ?? ?? ?? ?? 8B 15 ?? ?? ?? ?? 83 E8 01 A3 ?? ?? ?? ?? 8B 1C 82 81 FB FF FF \
			 00 00"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "append_to_list",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"56 66 0F 6E CA 66 0F 6E C0 53 66 0F 62 C1 66 0F 7E C6 66 0F 6F D0 66 0F 73 D0 20 89 F1 83 EC ?? 66 0F 7E C0 F3 0F 7E 4C 24 ?? 66 0F 6F \
			 C1"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "remove_from_list",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::OffsetByCall,
			"E8 ?? ?? ?? ?? 83 85 ?? ?? ?? ?? 01 8B 8D ?? ?? ?? ?? 83 C4 10 83 85 ?? ?? ?? ?? 08 39"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_length",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC ?? F3 0F 7E 4D 0C 8B 5D 08 66 0F 7E CA 83 EA 0C 80 FA 4B 77 ?? 66 0F 6F C1 0F B6 D2 66 0F 73 D0 20 66 0F 7E C0 \
			 FF 24 95 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "value_is_list",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 56 53 83 EC ?? F3 0F 7E 4D 08 8B 75 10 66 0F 7E CA 80 FA 55 0F 87 ?? ?? ?? ?? 80 FA 3B 76 ?? 8D 4A C4 B8 01 00 00 00 D3 E0 89 \
			 C1"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_misc_by_id",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::OffsetByCall,
			"E8 ?? ?? ?? ?? 89 85 ?? ?? ?? ?? 83 C4 10 31 DB 85 C0 74 03 0F B7 18 8B 85 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "to_string",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC ?? 0F B6 45 08 3C 45 77 ?? 3C 27 77 ?? 8D 50 FF 80 FA 26 77 ?? FF 24 85 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "runtime",
		versions: SINCE_516,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, RUNTIME_SIG),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "current_execution_context",
		versions: SINCE_516,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, RUNTIME_SIG),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "variable_names",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, GLOBAL_VARS_SIG),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(2))
	},
	Recipe {
		name: "suspended_procs",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SUSPENDED_SIG),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "suspended_procs_buffer",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SUSPENDED_SIG),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(2))
	},
	Recipe {
		name: "alist_table_count",
		versions: SINCE_516,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, ALIST_SIG),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "alist_table_ptr",
		versions: SINCE_516,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, ALIST_SIG),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "get_variable",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC 5C F3 0F 7E 4D 0C 8B 75 08 66 0F 6F C1 66 0F 7E C8"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "set_variable",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC 7C F3 0F 7E 55 08 8B 75 10 66 0F 6F C2 66 0F 7E D0"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_assoc_element",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC 3C F3 0F 7E 45 0C 8B 7D 08 0F 29 45 B8 66 0F 7E C0"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "append_to_list",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"56 66 0F 6E CA 66 0F 6E C0 53 66 0F 62 C1 66 0F 6F C8 66 0F 7E C6 66 0F 73 D1 20"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "remove_from_list",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 66 0F 6E CA 66 0F 6E C0 57 66 0F 62 C1 56 66 0F 6F C8 66 0F 7E C7 53"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_length",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC 2C F3 0F 7E 4D 0C 8B 5D 08 66 0F 7E C8 3C 39 77 ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "value_is_list",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 56 53 83 EC 20 F3 0F 7E 4D 08 8B 75 10 66 0F 7E CA 80 FA 54 0F 87 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "runtime",
		versions: LATE_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, RUNTIME_SIG_515),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "current_execution_context",
		versions: LATE_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, RUNTIME_SIG_515),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "to_string",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC 3C 0F B6 45 08 3C 23 77 ?? 84 C0 74 ?? 3C 23 77 ?? FF 24 85 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "dec_ref_count",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 56 53 83 EC 20 F3 0F 7E 4D 08 66 0F 6F C1 66 0F 7E C9 66 0F 73 D0 20 66 0F 7E C3 80 F9 4A"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_proc_array_entry",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::OffsetByCall,
			"E8 ?? ?? ?? ?? 0F B7 F6 89 C7 89 B5 ?? ?? ?? ?? 89 34 24 E8 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_string_table_entry",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 83 EC 18 8B 45 ?? 39 05 ?? ?? ?? ?? 76 ?? 8B 15 ?? ?? ?? ?? 8B 04 ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_string_id",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 89 CE 53 89 D3 83 EC 5C 8B 55 ?? 85 C0 88 55 ?? 0F 84 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "call_proc_by_id",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 81 EC ?? ?? 00 00 0F B6 45 14 81 7D ?? ?? ?? ?? 00 8B 55 0C 8B 4D 10"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "call_datum_proc_by_name",
		versions: EARLY_515,
		anchor: Anchor::Export(c"Byond_CallProcByStrId"),
		hops: &[11, 2],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_variable",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 81 EC ?? ?? 00 00 8B 55 0C 89 5D F4 8B 5D 10 89 75 F8 8B 75 08 89 7D FC 8B 7D 14"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "set_variable",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 81 EC ?? ?? 00 00 89 5D F4 8B 5D 08 8B 45 0C 89 75 F8 8B 55 18 89 7D FC 8B 75 10"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "inc_ref_count",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::OffsetByCall,
			"E8 ?? ?? ?? ?? 8B 43 ?? 80 48 ?? 04 8B 5D ?? 8B 75 ?? 8B 7D ?? 89 EC 5D"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "dec_ref_count",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::OffsetByCall,
			"E8 ?? ?? ?? ?? C7 06 00 00 00 00 C7 46 ?? 00 00 00 00 A1 ?? ?? ?? ?? 0F B7 50 ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_assoc_element",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 83 EC 58 89 5D F4 8B 5D 0C 89 75 F8 8B 75 10 89 7D FC 80 FB 3C 89 DF 0F 84 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "set_assoc_element",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 83 EC 68 89 5D F4 8B 5D 08 89 75 F8 8B 75 10 8B 45 14 89 7D FC 8B 7D 0C 80 FB 3C"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "create_list",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC 2C A1 ?? ?? ?? ?? 8B 75 ?? 85 C0 0F 84 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "append_to_list",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 83 EC 38 3C 54 89 5D ?? 8B 5D ?? 89 75 ?? 8B 75 ?? 89 7D ?? 76 ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "remove_from_list",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 83 EC 48 3C 54 89 5D ?? 89 C3 89 75 ?? 8B 75 ?? 89 7D ?? 8B 7D ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_length",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 57 56 53 83 EC 6C 8B 45 ?? 8B 5D ?? 3C 54 76 ?? 31 F6 8D 65 ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "value_is_list",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 83 EC 48 89 5D F4 8B 5D 08 89 75 F8 ?? ?? ?? ?? 89 7D FC 8B 7D 0C 89 DE 8D 46 F1"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "get_misc_by_id",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::OffsetByCall,
			"E8 ?? ?? ?? ?? 0F B7 55 ?? 03 1F 0F B7 4B ?? 89 8D ?? ?? ?? ?? 0F B7 5B ??"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "to_string",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 83 ?? ?? 89 5D F4 8D ?? ?? 89 75 F8 89 7D FC 80 ?? ?? ?? ?? ?? B8"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "runtime",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::OffsetByCall,
			"E8 ?? ?? ?? ?? 31 C0 8D B4 26 00 00 00 00 8B 5D ?? 8B 75 ?? 8B 7D ?? 89 EC"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "current_execution_context",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"A1 ?? ?? ?? ?? C7 44 24 ?? 00 00 00 00 C7 44 24 ?? 00 00 00 00 89 74 24"
		),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "variable_names",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"A1 ?? ?? ?? ?? 8B 13 8B 39 8B 75 ?? 8B 14 ?? 89 7D ?? 8B 3C ?? 83 EE 02"
		),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "suspended_procs",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"E8 ?? ?? ?? ?? A1 ?? ?? ?? ?? 3B 05 ?? ?? ?? ?? 0F 83 ?? ?? ?? ?? 8B 15 ?? ?? ?? ?? 3B 34 82 0F 85 ?? ?? ?? ?? 8B 8E 88 00 00 00"
		),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "suspended_procs_buffer",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"E8 ?? ?? ?? ?? A1 ?? ?? ?? ?? 3B 05 ?? ?? ?? ?? 0F 83 ?? ?? ?? ?? 8B 15 ?? ?? ?? ?? 3B 34 82 0F 85 ?? ?? ?? ?? 8B 8E 88 00 00 00"
		),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(2))
	},
	Recipe {
		name: "procdef_add",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"57 56 53 83 EC 10 A1 ?? ?? ?? ?? 8B 7C 24 20 85 C0 0F 84 ?? ?? ?? ?? 31 F6 31 DB EB ?? 8D 76 00 A1 ?? ?? ?? ?? 83 C3 01"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "misc_intern_copy",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"57 56 53 8B 1D ?? ?? ?? ?? 8B 7C 24 10 8B 74 24 14 85 DB 74 ?? 8B 43 08 A3 ?? ?? ?? ?? 66 89 33 0F B7 F6"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "obj_type_count",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, TYPE_MAP_ACCESSOR),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "proc_name_maps",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, TYPE_MAP_ACCESSOR),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "global_values",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, GLOBAL_VARS_SIG),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "global_vars",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"66 D1 EA 0F B7 D2 E8 ?? ?? ?? ?? 59 58 0F B7 07 50 53 E8 ?? ?? ?? ?? 89 C7 89 1C 24 A3 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "AllocShared",
		versions: EVERY_BUILD,
		anchor: Anchor::Export(c"_Z11AllocSharedm"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "FreeShared",
		versions: EVERY_BUILD,
		anchor: Anchor::Export(c"_Z10FreeSharedPv"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "CopyShared",
		versions: EVERY_BUILD,
		anchor: Anchor::Export(c"_Z10CopySharedPv"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "type_preorder",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, TYPE_LOADER),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(4))
	},
	Recipe {
		name: "type_preorder",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, TYPE_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(4))
	},
	Recipe {
		name: "type_appearance_cache",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, TYPE_LOADER),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(6))
	},
	Recipe {
		name: "type_appearance_cache",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, TYPE_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(8))
	},
	Recipe {
		name: "in_list_count",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, IN_LIST_LOADER),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "in_list_procs",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, IN_LIST_LOADER),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(2))
	},
	Recipe {
		name: "world_name_map",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"0F B6 45 ?? 89 7D 0C C7 45 08 ?? ?? ?? ?? 89 45 14 89 F0 0F B6 F0 89 75 10 8D 65 F4 5B 5E 5F 5D E9"
		),
		hops: &[],
		extract: Extract::Offset(10)
	},
	Recipe {
		name: "mob_count",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, MOB_LOADER),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "mobs",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, MOB_LOADER),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "instance_count",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, INSTANCE_LOADER),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "instances",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, INSTANCE_LOADER),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "register_typepath",
		versions: since(TYPEPATH_NONE_CHECK),
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"53 83 EC 18 8B 44 24 20 3B 05 ?? ?? ?? ?? 73 ?? 3D FF FF 00 00 74 ?? 69 D8 94 00 00 00 03 1D ?? ?? ?? ?? 74 ?? 80 BB 8C 00 00 00 00 74 \
			 ?? 8D 44 24 08 83 EC 04 6A 06"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "register_typepath",
		versions: until(LINUX_FRAMELESS, TYPEPATH_NONE_CHECK),
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"53 83 EC 18 8B 44 24 20 3B 05 ?? ?? ?? ?? 73 ?? 69 D8 94 00 00 00 03 1D ?? ?? ?? ?? 74 ?? 80 BB 8C 00 00 00 00 74 ?? 8D 44 24 08 83 EC \
			 04 6A 06"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "procdef_add",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 31 C0 89 E5 57 56 53 83 EC 2C 8B 35 ?? ?? ?? ?? 8B 7D 08 85 F6 74 ?? 31 F6 31 DB"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "misc_intern",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 B8 FF FF 00 00 89 E5 83 EC 68 89 5D F4 8B 5D 08 89 75 F8 89 7D FC 85 DB 74"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "obj_type_count",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, TYPE_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "proc_name_maps",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, TYPE_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(6))
	},
	Recipe {
		name: "global_values",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, VAR_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(3))
	},
	Recipe {
		name: "global_vars",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"66 D1 E8 0F B7 C0 89 44 24 04 E8 ?? ?? ?? ?? 0F B7 06 89 3C 24 89 44 24 04 E8 ?? ?? ?? ?? 89 3C 24 A3 ?? ?? ?? ??"
		),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "in_list_count",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, IN_LIST_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "in_list_procs",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, IN_LIST_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "mob_count",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, MOB_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "mobs",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, MOB_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(2))
	},
	Recipe {
		name: "instance_count",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, INSTANCE_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "instances",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, INSTANCE_LOADER_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "world_name_map",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"89 7C 24 0C 89 5C 24 08 C7 04 24 ?? ?? ?? ?? 89 74 24 04 E8 ?? ?? ?? ?? E9"
		),
		hops: &[],
		extract: Extract::Offset(11)
	},
	Recipe {
		name: "register_typepath",
		versions: until(TYPEPATHS, LINUX_FRAMELESS),
		anchor: Anchor::Signature(
			SignatureTreatment::NoOffset,
			"55 89 E5 53 83 EC 24 8B 45 08 3B 05 ?? ?? ?? ?? 73 ?? 69 D8 94 00 00 00 03 1D ?? ?? ?? ?? 74 ?? 80 BB 8C 00 00 00 00 74 ?? C7 44 24 08 \
			 06 00 00 00"
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_send",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_SEND_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_send",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_SEND),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "connection_count",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_SEND_EARLY),
		hops: &[0],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "connection_count",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_SEND),
		hops: &[0],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "connections",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_SEND_EARLY),
		hops: &[0],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "connections",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_SEND),
		hops: &[0],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "appearance_manager",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_GET_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::FirstAbsMem)
	},
	Recipe {
		name: "appearance_manager",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_GET),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::FirstAbsMem)
	},
	Recipe {
		name: "appearance_compare",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_COMPARE_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_compare",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_COMPARE),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_update_bounds",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_BOUNDS_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_update_bounds",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_BOUNDS),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_tree_unlink",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_TREE_UNLINK_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_tree_unlink",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_TREE_UNLINK),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_tree_rebalance",
		versions: EARLY_515,
		anchor: Anchor::Signature(
			SignatureTreatment::RewindTo {
				mask: APPEARANCE_REBALANCE_PROLOGUE_EARLY,
				window: APPEARANCE_REBALANCE_REWIND
			},
			APPEARANCE_REBALANCE_ALLOC_EARLY
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_tree_rebalance",
		versions: LATE_515,
		anchor: Anchor::Signature(
			SignatureTreatment::RewindTo {
				mask: APPEARANCE_REBALANCE_PROLOGUE,
				window: APPEARANCE_REBALANCE_REWIND
			},
			APPEARANCE_REBALANCE_ALLOC_515
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_tree_rebalance",
		versions: SINCE_516,
		anchor: Anchor::Signature(
			SignatureTreatment::RewindTo {
				mask: APPEARANCE_REBALANCE_PROLOGUE,
				window: APPEARANCE_REBALANCE_REWIND
			},
			APPEARANCE_REBALANCE_ALLOC
		),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_tree_unlink_tail",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_tree_unlink"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_node_left",
		versions: EARLY_515,
		anchor: Anchor::From("appearance_tree_unlink"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EAX })
	},
	Recipe {
		name: "appearance_node_left",
		versions: SINCE_515_1644,
		anchor: Anchor::From("appearance_tree_unlink"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::ECX })
	},
	Recipe {
		name: "appearance_node_right",
		versions: EARLY_515,
		anchor: Anchor::From("appearance_tree_unlink"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EAX,
			index: 1
		})
	},
	Recipe {
		name: "appearance_node_right",
		versions: SINCE_515_1644,
		anchor: Anchor::From("appearance_tree_unlink"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::ECX,
			index: 1
		})
	},
	Recipe {
		name: "appearance_node_parent",
		versions: EARLY_515,
		anchor: Anchor::From("appearance_tree_unlink"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EAX,
			index: 2
		})
	},
	Recipe {
		name: "appearance_node_parent",
		versions: SINCE_515_1644,
		anchor: Anchor::From("appearance_tree_unlink"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::ECX,
			index: 2
		})
	},
	Recipe {
		name: "appearance_node_smaller",
		versions: EARLY_515,
		anchor: Anchor::From("appearance_tree_unlink_tail"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EAX })
	},
	Recipe {
		name: "appearance_node_smaller",
		versions: SINCE_515_1644,
		anchor: Anchor::From("appearance_tree_unlink_tail"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::ECX })
	},
	Recipe {
		name: "appearance_node_larger",
		versions: EARLY_515,
		anchor: Anchor::From("appearance_tree_unlink_tail"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EAX,
			index: 1
		})
	},
	Recipe {
		name: "appearance_node_larger",
		versions: SINCE_515_1644,
		anchor: Anchor::From("appearance_tree_unlink_tail"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::ECX,
			index: 1
		})
	},
	Recipe {
		name: "appearance_node_color",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_tree_rebalance"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::ECX })
	},
	Recipe {
		name: "appearance_node_id",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_INSTALL_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EAX })
	},
	Recipe {
		name: "appearance_node_id",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_INSTALL),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EAX })
	},
	Recipe {
		name: "appearance_manager_tree",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_INSTALL_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EBX })
	},
	Recipe {
		name: "appearance_manager_tree",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_INSTALL),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::ESI })
	},
	Recipe {
		name: "appearance_manager_capacity",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_INSTALL_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 1
		})
	},
	Recipe {
		name: "appearance_manager_capacity",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_INSTALL_TABLE),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::ESI })
	},
	Recipe {
		name: "appearance_manager_table",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_INSTALL_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 2
		})
	},
	Recipe {
		name: "appearance_manager_table",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_INSTALL_TABLE),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::ESI,
			index: 1
		})
	},
	Recipe {
		name: "appearance_icon",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_compare"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 1
		})
	},
	Recipe {
		name: "appearance_overlays",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_compare"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 4
		})
	},
	Recipe {
		name: "appearance_underlays",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_compare"),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 5
		})
	},
	Recipe {
		name: "appearance_pointer_0_tag",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 2
		})
	},
	Recipe {
		name: "appearance_pointer_0_data",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 3
		})
	},
	Recipe {
		name: "appearance_pointer_1_tag",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 4
		})
	},
	Recipe {
		name: "appearance_pointer_1_data",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 5
		})
	},
	Recipe {
		name: "appearance_pointer_2_tag",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 6
		})
	},
	Recipe {
		name: "appearance_pointer_2_data",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 7
		})
	},
	Recipe {
		name: "appearance_pointer_0_data",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 2
		})
	},
	Recipe {
		name: "appearance_pointer_0_tag",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 3
		})
	},
	Recipe {
		name: "appearance_pointer_1_data",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 4
		})
	},
	Recipe {
		name: "appearance_pointer_1_tag",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 5
		})
	},
	Recipe {
		name: "appearance_pointer_2_data",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 6
		})
	},
	Recipe {
		name: "appearance_pointer_2_tag",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_POINTERS),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 7
		})
	},
	Recipe {
		name: "appearance_retain",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RETAIN_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_retain",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RETAIN_IMM),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_release",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_release",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_IMM),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_node_refcount",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_BODY_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::ESI })
	},
	Recipe {
		name: "appearance_node_refcount",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_IMM),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EBX })
	},
	Recipe {
		name: "appearance_extra_0",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_EXTRA_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::ESI })
	},
	Recipe {
		name: "appearance_extra_1",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_EXTRA_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::ESI,
			index: 2
		})
	},
	Recipe {
		name: "appearance_extra_2",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_EXTRA_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::ESI,
			index: 4
		})
	},
	Recipe {
		name: "appearance_extra_0",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_EXTRA),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EBX })
	},
	Recipe {
		name: "appearance_extra_1",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_EXTRA),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 2
		})
	},
	Recipe {
		name: "appearance_extra_2",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_EXTRA),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EBX,
			index: 4
		})
	},
	Recipe {
		name: "appearance_set",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_SET_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_set",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_SET),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_turf_set",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_obj_count",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_obj_table",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_mob_count",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_mob_table",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_area_count",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_area_table",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_image_count",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_image_table",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_turf_count",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_turf_set"),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "appearance_turf_indices",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_turf_set"),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(1))
	},
	Recipe {
		name: "appearance_turf_records",
		versions: EARLY_515,
		anchor: Anchor::From("appearance_turf_set"),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(2))
	},
	Recipe {
		name: "appearance_turf_records",
		versions: SINCE_515_1644,
		anchor: Anchor::From("appearance_turf_set"),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(3))
	},
	Recipe {
		name: "appearance_turf_gc",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_TURF_GC_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_turf_gc",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_TURF_GC),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_turf_record_count",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_turf_gc"),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(0))
	},
	Recipe {
		name: "appearance_turf_gc_last",
		versions: EARLY_515,
		anchor: Anchor::From("appearance_turf_gc"),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(3))
	},
	Recipe {
		name: "appearance_turf_gc_last",
		versions: SINCE_515_1644,
		anchor: Anchor::From("appearance_turf_gc"),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::NthAbsMem(2))
	},
	Recipe {
		name: "appearance_misc_release",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_MISC_RELEASE_EARLY),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_misc_release",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, APPEARANCE_MISC_RELEASE),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_obj_appearance",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_obj_secondary_0",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_obj_secondary_1",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_mob_appearance",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_mob_secondary_0",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_mob_secondary_1",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_area_appearance",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_image_appearance",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_node_step_x",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_node_step_y",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_set"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_turf_record_appearance",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_turf_gc"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_turf_record_misc",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_turf_gc"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "appearance_turf_record_pinned",
		versions: EVERY_BUILD,
		anchor: Anchor::From("appearance_turf_gc"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "execute_instruction",
		versions: SINCE_516,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, DISPATCH_MASK),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "execute_instruction",
		versions: LATE_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, DISPATCH_MASK_515),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "execute_instruction",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, DISPATCH_MASK_EARLY_515),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "Byond_ReadPointer",
		versions: EVERY_BUILD,
		anchor: Anchor::Export(c"Byond_ReadPointer"),
		hops: &[],
		extract: Extract::Entry
	},
	Recipe {
		name: "world_skin",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SKIN_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::FirstAbsMem)
	},
	Recipe {
		name: "world_skin",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SKIN),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::FirstAbsMem)
	},
	Recipe {
		name: "world_skin_data",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SKIN_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EAX })
	},
	Recipe {
		name: "world_skin_data",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SKIN),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EAX })
	},
	Recipe {
		name: "world_skin_field",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SKIN_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EAX,
			index: 1
		})
	},
	Recipe {
		name: "world_skin_field",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SKIN),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EAX,
			index: 1
		})
	},
	Recipe {
		name: "client_script_send",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SCRIPT_EARLY),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::FirstAbsMem)
	},
	Recipe {
		name: "client_script_send",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SCRIPT),
		hops: &[],
		extract: Extract::AbsMem(OperandSelect::FirstAbsMem)
	},
	Recipe {
		name: "client_script_data",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SCRIPT_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EDX })
	},
	Recipe {
		name: "client_script_data",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SCRIPT),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EAX })
	},
	Recipe {
		name: "client_script_count",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SCRIPT_EARLY),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::First { base: Register::EAX })
	},
	Recipe {
		name: "client_script_count",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, SCRIPT),
		hops: &[],
		extract: Extract::RegMemDisp(RegMemDispSelect::Nth {
			base: Register::EAX,
			index: 1
		})
	},
	Recipe {
		name: "guest_key_formatter_call",
		versions: EARLY_515,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, GUEST_KEY_EARLY),
		hops: &[],
		extract: Extract::Offset(25)
	},
	Recipe {
		name: "guest_key_formatter_call",
		versions: SINCE_515_1644,
		anchor: Anchor::Signature(SignatureTreatment::NoOffset, GUEST_KEY),
		hops: &[],
		extract: Extract::Offset(13)
	}
];

pub(super) fn resolve_custom(
	module: &Module,
	recipe: &Recipe,
	resolve_dep: impl Fn(&str) -> Result<usize, String>
) -> Option<Result<ResolvedRecipe, String>> {
	match recipe.name {
		"appearance_tree_rebalance" => Some(resolve_appearance_rebalance(module, recipe)),
		"appearance_tree_unlink" => Some(resolve_appearance_unlink(module, recipe, resolve_dep)),
		"appearance_retain" if recipe.versions == SINCE_515_1644 => Some(resolve_appearance_retain_late(module, recipe)),
		"appearance_release" if recipe.versions == SINCE_515_1644 => Some(resolve_appearance_release_late(module, recipe)),
		_ => None
	}
}

fn verify_wrapper_tail_jumps(module: &Module, wrapper: usize, imm: usize, name: &str) -> Result<(), String> {
	let body = module_slice(module, wrapper, 0x38).ok_or_else(|| format!("{name} wrapper is truncated"))?;
	if body[..14] != [0x53, 0x83, 0xEC, 0x08, 0x8B, 0x5C, 0x24, 0x10, 0x81, 0xFB, 0xFF, 0xFF, 0x00, 0x00] {
		return Err(format!("{name} wrapper prologue does not match expected shape"));
	}
	let mut off = 14usize;
	if body.get(off) == Some(&0x74) {
		off += 2;
	} else if body.get(off..off + 2) == Some(&[0x0F, 0x84]) {
		off += 6;
	} else {
		return Err(format!("{name} wrapper sentinel branch does not match expected shape"));
	}
	if body.get(off..off + 4) != Some(&[0x83, 0xEC, 0x0C, 0x68]) {
		return Err(format!("{name} wrapper lock setup does not match expected shape"));
	}
	off += 8;
	if body.get(off) != Some(&0xE8) {
		return Err(format!("{name} wrapper lock call does not match expected shape"));
	}
	off += 5;
	if body.get(off..off + 5) != Some(&[0x83, 0xC4, 0x10, 0x84, 0xC0]) {
		return Err(format!("{name} wrapper lock result check does not match expected shape"));
	}
	off += 5;
	if body.get(off) == Some(&0x74) {
		off += 2;
	} else if body.get(off..off + 2) == Some(&[0x0F, 0x84]) {
		off += 6;
	} else {
		return Err(format!("{name} wrapper fast-path branch does not match expected shape"));
	}
	if body.get(off..off + 7) != Some(&[0x83, 0xC4, 0x08, 0x89, 0xD8, 0x5B, 0xE9]) {
		return Err(format!("{name} wrapper does not tail-jump to its immediate helper"));
	}
	if branch_target(module, wrapper + off + 6, 1) != Some(imm) {
		return Err(format!("{name} wrapper tail-jump does not target its immediate helper"));
	}
	Ok(())
}

fn resolve_appearance_retain_late(module: &Module, recipe: &Recipe) -> Result<ResolvedRecipe, String> {
	let imm = Signature::new(SignatureTreatment::NoOffset, APPEARANCE_RETAIN_IMM)
		.find(module, recipe.name)
		.map_err(|err| err.to_string())?;
	let body = module_slice(module, imm, 0x160).ok_or_else(|| "appearance_retain immediate helper is truncated".to_owned())?;
	let mut found = None;
	for off in 0..body.len().saturating_sub(36) {
		if body[off..off + 3] == [0x58, 0xFF, 0xB3]
			&& body[off + 7] == 0xE8
			&& body[off + 12..off + 15] == [0x58, 0xFF, 0xB3]
			&& body[off + 19] == 0xE8
			&& body[off + 24..off + 27] == [0x58, 0xFF, 0xB3]
			&& body[off + 31] == 0xE8
		{
			let site = imm + off + 7;
			let t0 = branch_target(module, site, 1);
			let t1 = branch_target(module, imm + off + 19, 1);
			let t2 = branch_target(module, imm + off + 31, 1);
			let Some(wrapper) = t0 else {
				continue;
			};
			if t1 == Some(wrapper) && t2 == Some(wrapper) {
				let _ = read_u32(module, imm + off + 3);
				found = Some((wrapper, site));
				break;
			}
		}
	}
	let (wrapper, site) = found.ok_or_else(|| "could not locate appearance_retain calls inside immediate helper".to_owned())?;
	verify_wrapper_tail_jumps(module, wrapper, imm, "appearance_retain")?;
	Ok(ResolvedRecipe {
		value: wrapper,
		extraction_address: site
	})
}

fn resolve_appearance_release_late(module: &Module, recipe: &Recipe) -> Result<ResolvedRecipe, String> {
	let imm = Signature::new(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_IMM)
		.find(module, recipe.name)
		.map_err(|err| err.to_string())?;
	let extra = Signature::new(SignatureTreatment::NoOffset, APPEARANCE_RELEASE_EXTRA)
		.find(module, recipe.name)
		.map_err(|err| err.to_string())?;
	let distance = extra
		.checked_sub(imm)
		.ok_or_else(|| "appearance_release extra-ref block precedes immediate helper".to_owned())?;
	if distance > 0x300 {
		return Err("appearance_release extra-ref block is outside immediate helper".to_owned());
	}
	let site = extra + 19;
	let wrapper = branch_target(module, site, 1).ok_or_else(|| "appearance_release call target is invalid".to_owned())?;
	if branch_target(module, extra + 43, 1) != Some(wrapper) || branch_target(module, extra + 67, 1) != Some(wrapper) {
		return Err("appearance_release extra-ref calls do not share the same target".to_owned());
	}
	verify_wrapper_tail_jumps(module, wrapper, imm, "appearance_release")?;
	Ok(ResolvedRecipe {
		value: wrapper,
		extraction_address: site
	})
}

fn matches_mask_at(module: &Module, address: usize, mask: &[Option<u8>]) -> bool {
	let Some(slice) = module_slice(module, address, mask.len()) else {
		return false;
	};
	mask.iter().zip(slice).all(|(want, got)| want.is_none_or(|expected| expected == *got))
}

fn resolve_appearance_rebalance(module: &Module, recipe: &Recipe) -> Result<ResolvedRecipe, String> {
	let Anchor::Signature(SignatureTreatment::RewindTo { mask: prologue_mask, window }, alloc_mask) = recipe.anchor else {
		return Err("unexpected recipe shape for appearance_tree_rebalance".to_owned());
	};
	let alloc_addr = Signature::new(SignatureTreatment::NoOffset, alloc_mask)
		.find(module, recipe.name)
		.map_err(|err| err.to_string())?;
	if !module.is_executable(alloc_addr) {
		return Err("appearance_tree_rebalance allocation branch is not in executable memory".to_owned());
	}
	let alloc_len = parse_mask(alloc_mask).len();
	let jmp_offset = alloc_len
		.checked_sub(5)
		.ok_or_else(|| "appearance_tree_rebalance allocation mask is too short".to_owned())?;
	let jmp_addr = alloc_addr
		.checked_add(jmp_offset)
		.ok_or_else(|| "appearance_tree_rebalance jump address overflow".to_owned())?;
	if module_slice(module, jmp_addr, 1) != Some(&[0xE9]) {
		return Err("appearance_tree_rebalance allocation branch does not end with a jump".to_owned());
	}
	let after_je = branch_target(module, jmp_addr, 1).ok_or_else(|| "appearance_tree_rebalance allocation jump target is invalid".to_owned())?;
	let prologue = parse_mask(prologue_mask);
	let prologue_len = prologue
		.len()
		.checked_add(4)
		.ok_or_else(|| "appearance_tree_rebalance prologue length overflow".to_owned())?;
	let entry = after_je
		.checked_sub(prologue_len)
		.ok_or_else(|| "appearance_tree_rebalance entry underflow".to_owned())?;
	let distance = alloc_addr
		.checked_sub(entry)
		.ok_or_else(|| "appearance_tree_rebalance allocation branch precedes its entry".to_owned())?;
	if distance > window || !module.is_executable(entry) || !matches_mask_at(module, entry, &prologue) {
		return Err("appearance_tree_rebalance prologue does not match its allocation branch".to_owned());
	}
	let je_offset = prologue
		.len()
		.checked_sub(2)
		.ok_or_else(|| "appearance_tree_rebalance prologue mask is too short".to_owned())?;
	let je_addr = entry
		.checked_add(je_offset)
		.ok_or_else(|| "appearance_tree_rebalance branch address overflow".to_owned())?;
	let je_target = branch_target(module, je_addr, 2).ok_or_else(|| "appearance_tree_rebalance prologue branch target is invalid".to_owned())?;
	if je_target != alloc_addr {
		return Err("appearance_tree_rebalance prologue branch does not target its allocation block".to_owned());
	}
	Ok(ResolvedRecipe {
		value: entry,
		extraction_address: alloc_addr
	})
}

fn release_unlink_call_early(module: &Module, call_addr: usize) -> Option<(usize, usize, usize)> {
	let block_start = call_addr.checked_sub(10)?;
	let prefix = module_slice(module, block_start, 10)?;
	if prefix[0..4] != [0x89, 0x44, 0x24, 0x04] || prefix[4..6] != [0x89, 0x45] || prefix[7..10] != [0x89, 0x1C, 0x24] {
		return None;
	}
	let saved_slot = prefix[6];
	let suffix = module_slice(module, call_addr.checked_add(5)?, 4)?;
	if suffix != [0x8B, 0x45, saved_slot, 0xE9] {
		return None;
	}
	let after_jne = branch_target(module, call_addr.checked_add(8)?, 1)?;
	let site = after_jne.checked_sub(16)?;
	if !module.is_executable(site) {
		return None;
	}
	let site_bytes = module_slice(module, site, 16)?;
	if site_bytes[0] != 0xE8 || site_bytes[5..8] != [0x66, 0x83, 0x78] || site_bytes[9] != 0x00 || site_bytes[10..12] != [0x0F, 0x85] {
		return None;
	}
	if branch_target(module, site.checked_add(10)?, 2)? != block_start {
		return None;
	}
	let color_disp = usize::from(site_bytes[8]);
	Some((site, branch_target(module, site, 1)?, color_disp))
}

fn release_unlink_call_late(module: &Module, call_addr: usize) -> Option<(usize, usize, usize)> {
	let block_start = call_addr.checked_sub(5)?;
	if module_slice(module, block_start, 5) != Some(&[0x83, 0xEC, 0x08, 0x50, 0x53]) {
		return None;
	}
	if module_slice(module, call_addr.checked_add(5)?, 4) != Some(&[0x83, 0xC4, 0x10, 0xE9]) {
		return None;
	}
	let after_jne = branch_target(module, call_addr.checked_add(8)?, 1)?;
	let site = after_jne.checked_sub(21)?;
	if !module.is_executable(site) {
		return None;
	}
	let site_bytes = module_slice(module, site, 21)?;
	if site_bytes[0] != 0xE8 || site_bytes[5..11] != [0x83, 0xC4, 0x10, 0x66, 0x83, 0x78] || site_bytes[12..17] != [0x00, 0x89, 0xC6, 0x0F, 0x85] {
		return None;
	}
	if branch_target(module, site.checked_add(15)?, 2)? != block_start {
		return None;
	}
	let color_disp = usize::from(site_bytes[11]);
	Some((site, branch_target(module, site, 1)?, color_disp))
}

fn resolve_appearance_unlink(
	module: &Module,
	recipe: &Recipe,
	resolve_dep: impl Fn(&str) -> Result<usize, String>
) -> Result<ResolvedRecipe, String> {
	let Anchor::Signature(SignatureTreatment::NoOffset, unlink_mask) = recipe.anchor else {
		return Err("unexpected recipe shape for appearance_tree_unlink".to_owned());
	};
	let candidates: Vec<usize> = Signature::new(SignatureTreatment::NoOffset, unlink_mask)
		.find_all(module, recipe.name)
		.map_err(|err| err.to_string())?
		.into_iter()
		.filter(|&addr| module.is_executable(addr))
		.collect();
	if candidates.is_empty() {
		return Err("no match for: appearance_tree_unlink".to_owned());
	}
	let rebalance = resolve_dep("appearance_tree_rebalance")?;
	let rebalance_color = byond_scan::disasm::reg_mem_disp_operand(
		module,
		rebalance,
		RegMemDispSelect::First { base: Register::ECX },
		"appearance_node_color"
	)
	.map_err(|err| format!("could not read color offset from appearance_tree_rebalance ({err})"))?;
	let is_early = unlink_mask == APPEARANCE_TREE_UNLINK_EARLY;
	let image = module.range();
	let start = module.range_start();
	let mut matched: Option<ResolvedRecipe> = None;

	for (offset, &byte) in image.iter().enumerate().take(image.len().saturating_sub(4)) {
		if byte != 0xE8 {
			continue;
		}
		let Some(call_addr) = start.checked_add(offset) else {
			continue;
		};
		if !module.is_executable(call_addr) || branch_target(module, call_addr, 1) != Some(rebalance) {
			continue;
		}
		let release_call = if is_early {
			release_unlink_call_early(module, call_addr)
		} else {
			release_unlink_call_late(module, call_addr)
		};
		let Some((site, target, release_color)) = release_call else {
			continue;
		};
		if release_color != rebalance_color {
			return Err(format!(
				"appearance release path tests color at 0x{release_color:X}, expected 0x{rebalance_color:X}"
			));
		}
		if !candidates.contains(&target) {
			return Err("appearance release path calls a function that does not match appearance_tree_unlink".to_owned());
		}
		if let Some(previous) = matched {
			if previous.value != target {
				return Err("ambiguous matches for appearance_tree_unlink across appearance release paths".to_owned());
			}
			continue;
		}
		matched = Some(ResolvedRecipe {
			value: target,
			extraction_address: site
		});
	}

	matched.ok_or_else(|| "no appearance release path matched both appearance_tree_unlink and appearance_tree_rebalance".to_owned())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn write_rel32(buf: &mut [u8], opcode_at: usize, opcode_len: usize, target: usize) {
		let next = opcode_at + opcode_len + 4;
		let rel = (target as isize - next as isize) as i32;
		buf[opcode_at + opcode_len..opcode_at + opcode_len + 4].copy_from_slice(&rel.to_le_bytes());
	}

	fn synthetic_early_release_module(release_color: u8, rebalance_color: u8) -> (Module, usize, usize) {
		let base = 0x1000usize;
		let mut buf = vec![0x90u8; 0x600];
		let unlink_off = 0x000usize;
		let unlink_bytes = [
			0x55, 0x89, 0xE5, 0x57, 0x56, 0x53, 0x83, 0xEC, 0x04, 0x8B, 0x45, 0x0C, 0x85, 0xC0, 0x0F, 0x84, 0x20, 0x00, 0x00, 0x00, 0x90, 0x90, 0x90,
			0x90, 0x8B, 0x10, 0x85, 0xD2, 0x0F, 0x84, 0x10, 0x00, 0x00, 0x00, 0x8B, 0x48, 0x04, 0x85, 0xC9, 0x0F, 0x84, 0x00, 0x00, 0x00, 0x00, 0xC3
		];
		buf[unlink_off..unlink_off + unlink_bytes.len()].copy_from_slice(&unlink_bytes);

		let rebalance_off = 0x100usize;
		let rebalance_bytes = [0x66, 0x83, 0x79, rebalance_color, 0x00, 0xC3];
		buf[rebalance_off..rebalance_off + rebalance_bytes.len()].copy_from_slice(&rebalance_bytes);

		let site_off = 0x200usize;
		let cold_off = 0x280usize;
		buf[site_off] = 0xE8;
		write_rel32(&mut buf, site_off, 1, unlink_off);
		buf[site_off + 5..site_off + 12].copy_from_slice(&[0x66, 0x83, 0x78, release_color, 0x00, 0x0F, 0x85]);
		write_rel32(&mut buf, site_off + 10, 2, cold_off);

		buf[cold_off..cold_off + 10].copy_from_slice(&[0x89, 0x44, 0x24, 0x04, 0x89, 0x45, 0xE4, 0x89, 0x1C, 0x24]);
		let call_off = cold_off + 10;
		buf[call_off] = 0xE8;
		write_rel32(&mut buf, call_off, 1, rebalance_off);
		buf[call_off + 5..call_off + 9].copy_from_slice(&[0x8B, 0x45, 0xE4, 0xE9]);
		write_rel32(&mut buf, call_off + 8, 1, site_off + 16);

		let module = Module::from_parts(0, base, Box::leak(buf.into_boxed_slice()));
		(module, base + unlink_off, base + rebalance_off)
	}

	fn synthetic_late_release_module(release_color: u8, rebalance_color: u8) -> (Module, usize, usize) {
		let base = 0x1000usize;
		let mut buf = vec![0x90u8; 0x600];
		let unlink_off = 0x000usize;
		let unlink_bytes = [
			0x55, 0x57, 0x56, 0x53, 0x83, 0xEC, 0x04, 0x8B, 0x4C, 0x24, 0x1C, 0x8B, 0x74, 0x24, 0x18, 0x85, 0xC9, 0x0F, 0x84, 0x20, 0x00, 0x00, 0x00,
			0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x90, 0x8B, 0x11, 0x8B, 0x41, 0x04, 0x85, 0xD2, 0x0F, 0x84, 0x10, 0x00, 0x00, 0x00, 0x85,
			0xC0, 0x0F, 0x84, 0x00, 0x00, 0x00, 0x00, 0xC3
		];
		buf[unlink_off..unlink_off + unlink_bytes.len()].copy_from_slice(&unlink_bytes);

		let rebalance_off = 0x100usize;
		let rebalance_bytes = [0x66, 0x83, 0x79, rebalance_color, 0x00, 0xC3];
		buf[rebalance_off..rebalance_off + rebalance_bytes.len()].copy_from_slice(&rebalance_bytes);

		let site_off = 0x200usize;
		let cold_off = 0x280usize;
		buf[site_off] = 0xE8;
		write_rel32(&mut buf, site_off, 1, unlink_off);
		buf[site_off + 5..site_off + 17].copy_from_slice(&[0x83, 0xC4, 0x10, 0x66, 0x83, 0x78, release_color, 0x00, 0x89, 0xC6, 0x0F, 0x85]);
		write_rel32(&mut buf, site_off + 15, 2, cold_off);

		buf[cold_off..cold_off + 5].copy_from_slice(&[0x83, 0xEC, 0x08, 0x50, 0x53]);
		let call_off = cold_off + 5;
		buf[call_off] = 0xE8;
		write_rel32(&mut buf, call_off, 1, rebalance_off);
		buf[call_off + 5..call_off + 9].copy_from_slice(&[0x83, 0xC4, 0x10, 0xE9]);
		write_rel32(&mut buf, call_off + 8, 1, site_off + 21);

		let module = Module::from_parts(0, base, Box::leak(buf.into_boxed_slice()));
		(module, base + unlink_off, base + rebalance_off)
	}

	#[test]
	fn early_release_path_rejects_mismatched_color_displacement() {
		let recipe = RECIPES
			.iter()
			.find(|r| r.name == "appearance_tree_unlink" && r.versions == EARLY_515)
			.unwrap();
		let (good, unlink, rebalance) = synthetic_early_release_module(0x18, 0x18);
		let resolved = resolve_appearance_unlink(&good, recipe, |_| Ok(rebalance)).unwrap();
		assert_eq!(resolved.value, unlink);

		let (bad, _, rebalance) = synthetic_early_release_module(0x1A, 0x18);
		let err = resolve_appearance_unlink(&bad, recipe, |_| Ok(rebalance)).unwrap_err();
		assert!(err.contains("0x1A") && err.contains("0x18"), "{err}");
	}

	#[test]
	fn late_release_path_rejects_mismatched_color_displacement() {
		let recipe = RECIPES
			.iter()
			.find(|r| r.name == "appearance_tree_unlink" && r.versions == SINCE_515_1644)
			.unwrap();
		let (good, unlink, rebalance) = synthetic_late_release_module(0x18, 0x18);
		let resolved = resolve_appearance_unlink(&good, recipe, |_| Ok(rebalance)).unwrap();
		assert_eq!(resolved.value, unlink);

		let (bad, _, rebalance) = synthetic_late_release_module(0x1A, 0x18);
		let err = resolve_appearance_unlink(&bad, recipe, |_| Ok(rebalance)).unwrap_err();
		assert!(err.contains("0x1A") && err.contains("0x18"), "{err}");
	}

	#[test]
	fn wrapper_tail_jump_ignores_e9_bytes_in_aslr_immediates() {
		let base = 0x2000_0000usize;
		let mut buf = vec![0x90u8; 0x300];
		let imm_off = 0x40usize;
		let wrapper_off = 0x100usize;
		let wrapper = [
			0x53, 0x83, 0xEC, 0x08, 0x8B, 0x5C, 0x24, 0x10, 0x81, 0xFB, 0xFF, 0xFF, 0x00, 0x00, 0x74, 0x3E, 0x83, 0xEC, 0x0C, 0x68, 0xAC, 0xE9, 0xE9,
			0xF7, 0xE8, 0xE9, 0xE9, 0xE9, 0xFF, 0x83, 0xC4, 0x10, 0x84, 0xC0, 0x74, 0x0C, 0x83, 0xC4, 0x08, 0x89, 0xD8, 0x5B, 0xE9, 0x00, 0x00, 0x00,
			0x00
		];
		buf[wrapper_off..wrapper_off + wrapper.len()].copy_from_slice(&wrapper);
		write_rel32(&mut buf, wrapper_off + 42, 1, imm_off);
		let module = Module::from_parts(0, base, Box::leak(buf.into_boxed_slice()));
		verify_wrapper_tail_jumps(&module, base + wrapper_off, base + imm_off, "appearance_retain").unwrap();
		let err = verify_wrapper_tail_jumps(&module, base + wrapper_off, base + imm_off + 4, "appearance_retain").unwrap_err();
		assert!(err.contains("tail-jump does not target"), "{err}");
	}
}
