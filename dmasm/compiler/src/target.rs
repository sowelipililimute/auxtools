#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ByondVersion {
    pub major: u32,
    pub build: u32,
}

impl ByondVersion {
    pub const LATEST: ByondVersion = ByondVersion::new(516, 1689);

    pub const fn new(major: u32, build: u32) -> Self {
        ByondVersion { major, build }
    }

    pub const fn at_least(self, build: u32) -> bool {
        self.build >= build
    }

    pub fn read_as(self, ctx: &dreammaker::Context) {
        ctx.set_clamp_integer_literals(self.clamps_integer_literals());
        ctx.set_pre_1682_empty_parens(self.omits_empty_parens());
        ctx.set_pre_1646_ternary_waits(self.ternary_waits_in_parentheses());
        ctx.set_expansions_at_closing_line(true);
        ctx.set_pre_516_builtins(!self.declares_516_builtins());
        ctx.set_legacy_movable_image_builtins(self.legacy_movable_image_builtins());
        ctx.set_image_derived_mutable_appearance(self.image_derived_mutable_appearance());
        ctx.set_mutable_appearance_without_builtin_procs(
            self.mutable_appearance_without_builtin_procs(),
        );
        ctx.set_pre_1685_type_defaults(!self.compiles_parent_defaults_first());
    }
}

impl ByondVersion {
    pub(crate) const fn clamps_integer_literals(self) -> bool {
        !self.at_least(1644)
    }

    pub(crate) const fn omits_empty_parens(self) -> bool {
        !self.at_least(1682)
    }

    pub(crate) const fn ternary_waits_in_parentheses(self) -> bool {
        !self.at_least(1646)
    }

    pub(crate) const fn has_proc_macro(self) -> bool {
        self.at_least(1644)
    }

    pub(crate) const fn is_516(self) -> bool {
        self.at_least(1648)
    }

    pub(crate) const fn has_caller_and_callee(self) -> bool {
        self.is_516()
    }
}

impl ByondVersion {
    pub(crate) const fn folds_log_in_single(self) -> bool {
        self.at_least(1644)
    }

    pub(crate) const fn has_single_inverse_trig(self) -> bool {
        self.at_least(1644)
    }

    pub(crate) const fn rounds_colours_through_single(self) -> bool {
        self.at_least(1644)
    }

    pub(crate) const fn clamps_hsv_colours(self) -> bool {
        self.at_least(1657)
    }

    pub(crate) const fn folds_nan_tests_cleanly(self) -> bool {
        self.build == 1670 || self.at_least(1672)
    }

    pub(crate) const fn folds_within_nan_tests(self) -> bool {
        self.at_least(1670)
    }
}

impl ByondVersion {
    pub(crate) const fn drops_pointer_index(self) -> bool {
        self.at_least(1668)
    }

    pub(crate) const fn derefs_made_pointer(self) -> bool {
        self.at_least(1668)
    }

    pub(crate) const fn derefs_computed_place_value(self) -> bool {
        self.at_least(1668)
    }

    pub(crate) const fn derefs_safe_chain_before_restoring_cache(self) -> bool {
        self.at_least(1668)
    }

    pub(crate) const fn keeps_operators_under_deref(self) -> bool {
        self.at_least(1668)
    }

    pub(crate) const fn loads_deref_update_receiver(self) -> bool {
        self.at_least(1668)
    }

    pub(crate) const fn keeps_loop_variable_deref_chain(self) -> bool {
        self.at_least(1668)
    }

    pub(crate) const fn evaluates_key_value_value_place(self) -> bool {
        self.at_least(1670)
    }

    pub(crate) const fn keeps_safe_logical_null_tests(self) -> bool {
        self.at_least(1673)
    }

    pub(crate) const fn types_safe_logical_assignment(self) -> bool {
        self.at_least(1673)
    }

    pub(crate) const fn restores_cache_for_safe_element(self) -> bool {
        self.at_least(1685)
    }

    pub(crate) const fn keeps_zero_pick_weight(self) -> bool {
        self.at_least(1689)
    }
}

impl ByondVersion {
    pub(crate) const fn find_calls_compare_operator(self) -> bool {
        self.at_least(1674)
    }

    pub(crate) const fn discards_equivalence_result(self) -> bool {
        self.at_least(1674) && !self.at_least(1689)
    }

    pub(crate) const fn area_exit_calls_uncross(self) -> bool {
        self.at_least(1683)
    }
}

impl ByondVersion {
    pub const fn legacy_movable_image_builtins(self) -> bool {
        !self.at_least(1638)
    }

    pub const fn image_derived_mutable_appearance(self) -> bool {
        !self.at_least(1643)
    }

    pub const fn mutable_appearance_without_builtin_procs(self) -> bool {
        self.build == 1643
    }

    pub const fn visits_mutable_appearance_at_root(self) -> bool {
        self.at_least(1643)
    }

    pub const fn declares_516_builtins(self) -> bool {
        self.at_least(1648)
    }

    pub(crate) const BUILTIN_CONFIG_COUNT: usize = 5;

    pub(crate) const fn builtin_config_index(self) -> usize {
        if self.legacy_movable_image_builtins() {
            0
        } else if self.image_derived_mutable_appearance() {
            1
        } else if self.mutable_appearance_without_builtin_procs() {
            2
        } else if !self.declares_516_builtins() {
            3
        } else {
            4
        }
    }

    pub const fn compiles_parent_defaults_first(self) -> bool {
        self.at_least(1685)
    }

    pub const fn defers_list_proc_initializers(self) -> bool {
        self.at_least(1648)
    }

    pub const fn runs_scoped_reads_last(self) -> bool {
        self.at_least(1685)
    }
}

impl Default for ByondVersion {
    fn default() -> Self {
        Self::LATEST
    }
}

impl std::fmt::Display for ByondVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.major, self.build)
    }
}
