//! GATT service and characteristic UUIDs of the TFT, as `u128` so callers can
//! build whichever UUID type their BLE stack uses.

/// Start of the name the dash advertises under (`HONDA BTU A72F` on a
/// CBR650R). Its advertisement leaves out the security service, so a scan has
/// to go by name.
pub const NAME_PREFIX: &str = "HONDA BTU";

pub mod security {
    pub const SERVICE: u128 = 0x592c1017_9c7b_4a35_aba6_f268592fb8fc;
    pub const CONTROL_POINT: u128 = 0x4fa28b27_6938_48f8_980e_7c7c9acc6c1e;
    pub const DATA_SOURCE: u128 = 0xebb3656f_03a5_44ce_a22c_70cfccf5e247;
    pub const STATUS: u128 = 0xa65b7152_589e_4933_a426_8f729bfad439;
}

pub mod assignment {
    pub const SERVICE: u128 = 0xf0746e98_61d6_4570_be7e_7635c65c21cb;
    pub const CONTROL: u128 = 0x4f5fbe6b_474b_4820_833f_95bfbf525d9f;
}

pub mod vehicle {
    pub const SERVICE: u128 = 0x4d87b1ea_528b_4798_b002_e2e1442a2e86;
    pub const CATEGORY_ID: u128 = 0x3f033888_0211_472e_9405_6525d4e4ddc7;
    pub const DESTINATION_ID: u128 = 0x55f7910b_8cda_458b_9b54_8a7da8cd79d4;
    pub const DISPLAY_CAPABILITY: u128 = 0x0ad39e0b_b78d_4252_9917_1aa31a915da7;
    pub const SERIES_CODE: u128 = 0x5074e0e8_006f_41ac_aa0f_de6e4649a830;
    pub const SWITCH_TYPE: u128 = 0xddd14e97_636d_4338_a798_94cf7ce13667;
    pub const VEHICLE_TYPE: u128 = 0x5738696d_45b3_475f_81d8_cc685d56ec18;
}

pub mod data {
    pub const SERVICE: u128 = 0x8536e103_6771_4d4b_9702_287cb5e1340f;
    pub const CONTROL_POINT: u128 = 0xd2e23443_f1ad_4293_a70b_a9fd163f7b00;
    pub const FUNCTION_SOURCE: u128 = 0x6c060578_d1d9_460a_b86f_eb97f01b2227;
}

/// ATT MTU requested on connect.
pub const MTU: u16 = 247;
