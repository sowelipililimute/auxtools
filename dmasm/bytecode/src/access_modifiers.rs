macro_rules! access_modifiers {
	( $( $name:ident = $value:tt ),* $(,)? ) => {
        $(
            #[allow(non_upper_case_globals)]
            pub const $name: u32 = $value;
        )*
	}
}

access_modifiers! {
    Usr = 0xFFCD,
    Src = 0xFFCE,
    Args = 0xFFCF,
    Dot = 0xFFD0,
    PtrDeref = 0xFFD5,
    Cache = 0xFFD8,
    Arg = 0xFFD9,
    Local = 0xFFDA,
    Global = 0xFFDB,
    SetCache = 0xFFDC,
    DynamicProc = 0xFFDD,
    DynamicVerb = 0xFFDE,
    StaticProc = 0xFFDF,
    StaticVerb = 0xFFE0,

    CacheKey = 0xFFE3,
    CacheIndex = 0xFFE4,

    World = 0xFFE5,
    Null = 0xFFE6,
    Initial = 0xFFE7,
    IsSaved = 0xFFE8,
    PtrRef = 0xFFEF,
    Caller = 0xFFF0,
    Callee = 0xFFF1,
}

pub(crate) const STRING_NOT_MODIFIER_BIT: u32 = 0x1000_0000;

pub const CALLER_AND_CALLEE_BUILD: u32 = 1648;

pub fn has_caller_and_callee(byond_build: u32) -> bool {
    byond_build >= CALLER_AND_CALLEE_BUILD
}

pub fn is_access_modifier_for(value: u32, has_caller_and_callee: bool) -> bool {
    let last = match has_caller_and_callee {
        true => Callee,
        false => PtrRef,
    };
    (Usr..=last).contains(&value)
}
