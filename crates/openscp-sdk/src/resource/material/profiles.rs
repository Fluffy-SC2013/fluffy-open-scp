use super::{
    NONE,
    Pass::{self, *},
};
// Keep the prefilter and full identity match on the same source table.
macro_rules! profiles {
    ($(($size:literal,$hash:literal) => $pass:expr,)*) => {
        pub(super) fn lookup(words: usize, hash: u64) -> Option<Pass> {
            match (words, hash) {
                $(($size, $hash) => Some($pass),)*
                _ => None,
            }
        }
        pub(super) fn candidate(words: usize) -> bool {
            const SIZES: &[usize] = &[$($size,)*];
            SIZES.contains(&words)
        }
    };
}
profiles! {
        (121,0x968bde2a1f449835) => Shadow,
        (942,0x082556beec8a7e7c) => Building((523,"r4"),(537,"r1.x"),(845,"r3.xzw"),NONE,NONE),
        (412,0x0c952ac94eb7d853) => Building((261,"r3.xyz"),NONE,NONE,(304,"r1.xyz"),NONE),
        (1107,0x19ec793e692ef587) => Building((714,"r6"),(790,"r3.w"),(968,"r8.xzw"),NONE,(802,"r5.z")),
        (1107,0x2174880da4f70a83) => Building((714,"r6"),(790,"r3.w"),(968,"r8.xzw"),NONE,(802,"r5.z")),
        (483,0x261baa70402025c2) => Building((436,"r1.xzw"),NONE,NONE,NONE,NONE),
        (1303,0x26dee297ed5aa440) => Building((776,"r7"),(877,"r4.z"),(1055,"r8.xzw"),NONE,(889,"r7.w")),
        (1268,0x2d65e1e517331b0d) => Building((770,"r7"),(842,"r4.x"),(1020,"r8.xzw"),NONE,(854,"r6.w")),
        (659,0x3aa07fda5700a203) => Building((608,"r2.yzw"),NONE,NONE,NONE,NONE),
        (669,0x4114ecdcd5252282) => Building((614,"r2.yzw"),NONE,NONE,NONE,NONE),
        (1186,0x4af9166ddcb0a379) => Building((764,"r7"),(869,"r2.z"),(1047,"r10.xyz"),NONE,(881,"r7.z")),
        (659,0x512e90cdcc8a2106) => Building((608,"r2.yzw"),NONE,NONE,NONE,NONE),
        (1148,0x55b8e1b94690c939) => Building((726,"r6"),(831,"r2.z"),(1009,"r10.xyz"),NONE,(843,"r6.w")),
        (473,0x59f129be76bba22c) => Building((430,"r1.xzw"),NONE,NONE,NONE,NONE),
        (1148,0x66e9320faeba40a3) => Building((726,"r6"),(831,"r2.z"),(1009,"r10.xyz"),NONE,(843,"r6.w")),
        (365,0x682f75b4cd5fe7ad) => Building((214,"r3.xyz"),NONE,NONE,(257,"r0.yzw"),NONE),
        (906,0x685c2a449d0e6a85) => Building((608,"r6"),(622,"r0.w"),NONE,NONE,NONE),
        (1268,0x6c5e01b3191b6aef) => Building((738,"r6"),(839,"r5.z"),(1017,"r8.xzw"),NONE,(851,"r6.w")),
        (40,0x70bf0ee6002b71bd) => Bloom,
        (690,0x7234d6d5d597709f) => Building((639,"r2.yzw"),NONE,NONE,NONE,NONE),
        (669,0x82eb9c590657803b) => Building((614,"r2.yzw"),NONE,NONE,NONE,NONE),
        (1186,0x86046f85fddef10d) => Building((764,"r7"),(869,"r2.z"),(1047,"r10.xyz"),NONE,(881,"r7.z")),
        (1268,0x8bc96a770bd8ea28) => Building((738,"r6"),(839,"r5.z"),(1017,"r8.xzw"),NONE,(851,"r6.w")),
        (944,0x920e923a95d89f07) => Building((535,"r4"),(549,"r1.x"),NONE,NONE,NONE),
        (501,0x98698584ae2c4eb3) => Building((485,"r1.xyz"),NONE,NONE,NONE,NONE),
        (939,0x99f71b30dce27ede) => Building((390,"r4"),(458,"r0.y"),(651,"r5.xzw"),NONE,NONE),
        (1233,0x9cfb3077b14b6227) => Building((732,"r6"),(804,"r5.x"),(982,"r8.xzw"),NONE,(816,"r5.w")),
        (973,0xa13e020cd7e4cad3) => Building((541,"r4"),(555,"r1.x"),(863,"r7.xzw"),NONE,NONE),
        (134,0xa7d834c4fd22856e) => Cloud,
        (1268,0xa87de63b3a7f3b04) => Building((770,"r7"),(842,"r4.x"),(1020,"r8.xzw"),NONE,(854,"r6.w")),
        (1303,0xa88f6b6ae723e864) => Building((776,"r7"),(877,"r4.z"),(1055,"r8.xzw"),NONE,(889,"r7.w")),
        (323,0xac9128143a45bc3c) => Atmosphere,
        (653,0xb1d9f5c7157db4cd) => Glass,
        (353,0xb3a0fd9eaa64bec2) => Shallow,
        (184,0xb45aabe448c4cf29) => Bloom,
        (904,0xb494415fbb732ad5) => Building((558,"r6"),(610,"r0.y"),(807,"r2.xyz"),NONE,NONE),
        (913,0xb82e493079a62330) => Building((517,"r4"),(531,"r1.x"),NONE,NONE,NONE),
        (1145,0xc084c3c06e90ac3b) => Building((752,"r7"),(828,"r3.w"),(1006,"r10.xyz"),NONE,(840,"r6.w")),
        (118,0xc0e7c1cfbf393144) => Film,
        (688,0xc1fc03f06bc14219) => Water,
        (700,0xc781aca77636a1f2) => Building((645,"r2.yzw"),NONE,NONE,NONE,NONE),
        (365,0xd18683156ad7f86d) => Building((214,"r3.xyz"),NONE,NONE,(257,"r0.yzw"),NONE),
        (402,0xd2001741d8f758ec) => Building((261,"r3.xyz"),NONE,NONE,(304,"r1.xyz"),NONE),
        (700,0xd545fd5397ba0c9b) => Building((645,"r2.yzw"),NONE,NONE,NONE,NONE),
        (1151,0xd96ed73719cb960b) => Building((758,"r7"),(834,"r3.w"),(1012,"r10.xyz"),NONE,(846,"r6.w")),
        (355,0xdc3987a544a90fb1) => Building((214,"r3.xyz"),NONE,NONE,(257,"r0.yzw"),NONE),
        (1233,0xe13f0a8822b99100) => Building((732,"r6"),(804,"r5.x"),(982,"r8.xzw"),NONE,(816,"r5.w")),
        (875,0xe313e599fda192bc) => Building((552,"r6"),(604,"r0.y"),NONE,NONE,NONE),
        (690,0xef5649051d8cccda) => Building((639,"r2.yzw"),NONE,NONE,NONE,NONE),
        (511,0xf4fe1dbafa1891d6) => Building((491,"r1.xyz"),NONE,NONE,NONE,NONE),
}
