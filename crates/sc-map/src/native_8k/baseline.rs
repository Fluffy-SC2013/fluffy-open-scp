//! Decoded surface resources from user-confirmed map 408ea3ff...f23c4978.
//! These hashes identify build resources, never a supported-game-EXE whitelist.
// Output of surface_entries for the second stock library revision already
// pinned by runtime_targets. Select the complete family, never individual slots.
pub const RETAIL_PIXEL: [&str; 4] = [
    "395575afb1fd89d78c8b96ccf71651a2d465e7ba1edb5c8e3ce4f910307a98e4",
    "5b01aa29a6d6d7f401e8e33a90dee59ebbdbbfc36e50506d479a295b3b8ce4bc",
    "27952c43188192d1bcf488f6bb3115f804b1e65e0742cd58575456b960fe033c",
    "3a8c6a0a56ac24b5708babb58afc8352067051f1cb6de8e52b46b3d2c767d986",
];
pub const SURFACE: [(u32, [&str; 4]); 3] = [
    (
        0x40212004,
        [
            "5471e634601a98cda686b0d8142057e1688718edeb575d8b7a39a8c288f781c4",
            "5c813a790d8e45b038d22babb560c4d9c02ad8fc03095ba1be3cf7e0a9247c4f",
            "3f9d02f5a44f8f22d4f275d9d03fd57a4d60e3c7eaaf7a5d424b7e6abd748d27",
            "8750459d46d48e7d2f5192dcb6548b4e373ba6b89e09f26bf0ca725143fb79ca",
        ],
    ),
    (
        0x40212005,
        [
            "08b47f0ac45a2668788f935f97ad063ee2bb587346eb6ba294a41dfbca06dfa3",
            "324bd8330585fdece09a2680490ac4b33f964ef743c6b84c729d9e91391157c2",
            "324bd8330585fdece09a2680490ac4b33f964ef743c6b84c729d9e91391157c2",
            "324bd8330585fdece09a2680490ac4b33f964ef743c6b84c729d9e91391157c2",
        ],
    ),
    (
        0x40212015,
        [
            "13d7331e32d1d8a68d5c4a52501b139f3eaf42838b233903319d147c8d482410",
            "29360335bebccc4bc1ca5e99997b4f17d97a739b5d4294f75f1b43f1a8c08855",
            "29360335bebccc4bc1ca5e99997b4f17d97a739b5d4294f75f1b43f1a8c08855",
            "29360335bebccc4bc1ca5e99997b4f17d97a739b5d4294f75f1b43f1a8c08855",
        ],
    ),
];
