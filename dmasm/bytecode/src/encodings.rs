pub mod var_flags {
    pub const STATIC: u32 = 0x1;
    pub const CONST: u32 = 0x2;
    pub const TMP: u32 = 0x4;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ChoiceSource {
    None = 0x00,
    View = 0x01,
    OView = 0x02,
    UsrLoc = 0x03,
    Range = 0x05,
    ORange = 0x06,
    Usr = 0x08,
    World = 0x10,
    UsrSelf = 0x20,
    List = 0x40,
}

impl ChoiceSource {
    pub const fn word(self) -> u32 {
        self as u32
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InClause {
    pub source: ChoiceSource,
    pub range: u32,
}

impl InClause {
    pub const NO_RANGE: u32 = 0x7D;
    pub const NOT_RANGED: u32 = 0x7F;
    pub const SETTING_UNRANGED: u32 = 0xFF;

    pub const fn encode(self) -> u32 {
        self.range << 8 | self.source.word()
    }
}
