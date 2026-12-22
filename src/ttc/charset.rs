//! Character sets of the database. Column values are converted by the server; text inside object
//! images and direct path rows is not, so the client converts it.
use super::caps::{AL16UTF16, AL32UTF8, UTF8};
use crate::error::{Error, Result};
use crate::{Bind, Connection, SqlType};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

/// Upper halves of the single-byte character sets, by Oracle character set id. NUL marks an
/// unassigned code.
static TABLES: &[(u16, &str)] = &[
    (1, "\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0"),
    (4, "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}"),
    (10, "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}"),
    (31, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ"),
    (32, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}Ą˘Ł¤ĽŚ§¨ŠŞŤŹ\u{ad}ŽŻ°ą˛ł´ľśˇ¸šşťź˝žżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙"),
    (33, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}Ħ˘£¤\0Ĥ§¨İŞĞĴ\u{ad}\0Ż°ħ²³´µĥ·¸ışğĵ½\0żÀÁÂ\0ÄĊĈÇÈÉÊËÌÍÎÏ\0ÑÒÓÔĠÖ×ĜÙÚÛÜŬŜßàáâ\0äċĉçèéêëìíîï\0ñòóôġö÷ĝùúûüŭŝ˙"),
    (34, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ĄĸŖ¤ĨĻ§¨ŠĒĢŦ\u{ad}Ž¯°ą˛ŗ´ĩļˇ¸šēģŧŊžŋĀÁÂÃÄÅÆĮČÉĘËĖÍÎĪĐŅŌĶÔÕÖ×ØŲÚÛÜŨŪßāáâãäåæįčéęëėíîīđņōķôõö÷øųúûüũū˙"),
    (35, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ЁЂЃЄЅІЇЈЉЊЋЌ\u{ad}ЎЏАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя№ёђѓєѕіїјљњћќ§ўџ"),
    (36, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}\0\0\0¤\0\0\0\0\0\0\0\u{60c}\u{ad}\0\0\0\0\0\0\0\0\0\0\0\0\0\u{61b}\0\0\0\u{61f}\0\u{621}\u{622}\u{623}\u{624}\u{625}\u{626}\u{627}\u{628}\u{629}\u{62a}\u{62b}\u{62c}\u{62d}\u{62e}\u{62f}\u{630}\u{631}\u{632}\u{633}\u{634}\u{635}\u{636}\u{637}\u{638}\u{639}\u{63a}\0\0\0\0\0\u{640}\u{641}\u{642}\u{643}\u{644}\u{645}\u{646}\u{647}\u{648}\u{649}\u{64a}\u{64b}\u{64c}\u{64d}\u{64e}\u{64f}\u{650}\u{651}\u{652}\0\0\0\0\0\0\0\0\0\0\0\0\0"),
    (37, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}‘’£€₯¦§¨©ͺ«¬\u{ad}\0―°±²³΄΅Ά·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\0ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\0"),
    (38, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}\0¢£¤¥¦§¨©×«¬\u{ad}®¯°±²³´µ¶·¸¹÷»¼½¾\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0‗\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4}\u{5d5}\u{5d6}\u{5d7}\u{5d8}\u{5d9}\u{5da}\u{5db}\u{5dc}\u{5dd}\u{5de}\u{5df}\u{5e0}\u{5e1}\u{5e2}\u{5e3}\u{5e4}\u{5e5}\u{5e6}\u{5e7}\u{5e8}\u{5e9}\u{5ea}\0\0\u{200e}\u{200f}\0"),
    (39, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ"),
    (40, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}ĄĒĢĪĨĶ§ĻĐŠŦŽ\u{ad}ŪŊ°ąēģīĩķ·ļđšŧž―ūŋĀÁÂÃÄÅÆĮČÉĘËĖÍÎÏÐŅŌÓÔÕÖŨØŲÚÛÜÝÞßāáâãäåæįčéęëėíîïðņōóôõöũøųúûüýþĸ"),
    (41, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}\u{e01}\u{e02}\u{e03}\u{e04}\u{e05}\u{e06}\u{e07}\u{e08}\u{e09}\u{e0a}\u{e0b}\u{e0c}\u{e0d}\u{e0e}\u{e0f}\u{e10}\u{e11}\u{e12}\u{e13}\u{e14}\u{e15}\u{e16}\u{e17}\u{e18}\u{e19}\u{e1a}\u{e1b}\u{e1c}\u{e1d}\u{e1e}\u{e1f}\u{e20}\u{e21}\u{e22}\u{e23}\u{e24}\u{e25}\u{e26}\u{e27}\u{e28}\u{e29}\u{e2a}\u{e2b}\u{e2c}\u{e2d}\u{e2e}\u{e2f}\u{e30}\u{e31}\u{e32}\u{e33}\u{e34}\u{e35}\u{e36}\u{e37}\u{e38}\u{e39}\u{e3a}\0\0\0\0\u{e3f}\u{e40}\u{e41}\u{e42}\u{e43}\u{e44}\u{e45}\u{e46}\u{e47}\u{e48}\u{e49}\u{e4a}\u{e4b}\u{e4c}\u{e4d}\u{e4e}\u{e4f}\u{e50}\u{e51}\u{e52}\u{e53}\u{e54}\u{e55}\u{e56}\u{e57}\u{e58}\u{e59}\u{e5a}\u{e5b}\0\0\0\0"),
    (45, "€\0‚ƒ„…†‡ˆ‰\0‹Œ\0\0\0\0‘’“”•–—˜™\0›œ\0\0Ÿ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂĂÄÅÆÇÈÉÊË\u{300}ÍÎÏĐÑ\u{309}ÓÔƠÖ×ØÙÚÛÜƯ\u{303}ßàáâăäåæçèéêë\u{301}íîïđñ\u{323}óôơö÷øùúûüư₫ÿ"),
    (46, "\u{80}\u{81}\u{82}\u{83}\u{84}\u{85}\u{86}\u{87}\u{88}\u{89}\u{8a}\u{8b}\u{8c}\u{8d}\u{8e}\u{8f}\u{90}\u{91}\u{92}\u{93}\u{94}\u{95}\u{96}\u{97}\u{98}\u{99}\u{9a}\u{9b}\u{9c}\u{9d}\u{9e}\u{9f}\u{a0}¡¢£€¥Š§š©ª«¬\u{ad}®¯°±²³Žµ¶·ž¹º»ŒœŸ¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ"),
    (51, "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷═║╒ёє╔ії╗╘╙╚╛ґ╝╞╟╠╡ЁЄ╣ІЇ╦╧╨╩╪Ґ╬©юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ"),
    (150, "ÇüéâäůćçłëŐőîŹÄĆÉĹĺôöĽľŚśÖÜŤťŁ×čáíóúĄąŽžĘę¬źČş«»░▒▓│┤ÁÂĚŞ╣║╗╝Żż┐└┴┬├─┼Ăă╚╔╩╦╠═╬¤đĐĎËďŇÍÎě┘┌█▄ŢŮ▀ÓßÔŃńňŠšŔÚŕŰýÝţ´\u{ad}˝˛ˇ˘§÷¸°¨˙űŘř■\u{a0}"),
    (152, "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}"),
    (170, "€\0‚\0„…†‡\0‰Š‹ŚŤŽŹ\0‘’“”•–—\0™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙"),
    (171, "ЂЃ‚ѓ„…†‡€‰Љ‹ЊЌЋЏђ‘’“”•–—\0™љ›њќћџ\u{a0}ЎўЈ¤Ґ¦§Ё©Є«¬\u{ad}®Ї°±Ііґµ¶·ё№є»јЅѕїАБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмнопрстуфхцчшщъыьэюя"),
    (174, "€\0‚ƒ„…†‡\0‰\0‹\0\0\0\0\0‘’“”•–—\0™\0›\0\0\0\0\u{a0}΅Ά£¤¥¦§¨©\0«¬\u{ad}®―°±²³΄µ¶·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\0ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\0"),
    (175, "€\0‚ƒ„…†‡ˆ‰\0‹\0\0\0\0\0‘’“”•–—˜™\0›\0\0\0\0\u{a0}¡¢£₪¥¦§¨©×«¬\u{ad}®¯°±²³´µ¶·¸¹÷»¼½¾¿\u{5b0}\u{5b1}\u{5b2}\u{5b3}\u{5b4}\u{5b5}\u{5b6}\u{5b7}\u{5b8}\u{5b9}\0\u{5bb}\u{5bc}\u{5bd}\u{5be}\u{5bf}\u{5c0}\u{5c1}\u{5c2}\u{5c3}\u{5f0}\u{5f1}\u{5f2}\u{5f3}\u{5f4}\0\0\0\0\0\0\0\u{5d0}\u{5d1}\u{5d2}\u{5d3}\u{5d4}\u{5d5}\u{5d6}\u{5d7}\u{5d8}\u{5d9}\u{5da}\u{5db}\u{5dc}\u{5dd}\u{5de}\u{5df}\u{5e0}\u{5e1}\u{5e2}\u{5e3}\u{5e4}\u{5e5}\u{5e6}\u{5e7}\u{5e8}\u{5e9}\u{5ea}\0\0\u{200e}\u{200f}\0"),
    (177, "€\0‚ƒ„…†‡ˆ‰Š‹Œ\0\0\0\0‘’“”•–—˜™š›œ\0\0Ÿ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏĞÑÒÓÔÕÖ×ØÙÚÛÜİŞßàáâãäåæçèéêëìíîïğñòóôõö÷øùúûüışÿ"),
    (178, "€\0‚ƒ„…†‡ˆ‰Š‹Œ\0Ž\0\0‘’“”•–—˜™š›œ\0žŸ\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ"),
    (179, "€\0‚\0„…†‡\0‰\0‹\0¨ˇ¸\0‘’“”•–—\0™\0›\0¯˛\0\u{a0}\0¢£¤\0¦§Ø©Ŗ«¬\u{ad}®Æ°±²³´µ¶·ø¹ŗ»¼½¾æĄĮĀĆÄÅĘĒČÉŹĖĢĶĪĻŠŃŅÓŌÕÖ×ŲŁŚŪÜŻŽßąįāćäåęēčéźėģķīļšńņóōõö÷ųłśūüżž˙"),
    (196, "─│┌┐└┘├┤┬┴┼▀▄█▌▐░▒▓⌠■∙√≈≤≥\u{a0}⌡°²·÷═║╒ё╓╔╕╖╗╘╙╚╛╜╝╞╟╠╡Ё╢╣╤╥╦╧╨╩╪╫╬©юабцдефгхийклмнопярстужвьызшэщчъЮАБЦДЕФГХИЙКЛМНОПЯРСТУЖВЬЫЗШЭЩЧЪ"),
    (560, "€\u{67e}‚ƒ„…†‡ˆ‰\u{679}‹Œ\u{686}\u{698}\u{688}\u{6af}‘’“”•–—\u{6a9}™\u{691}›œ\u{200c}\u{200d}\u{6ba}\u{a0}\u{60c}¢£¤¥¦§¨©\u{6be}«¬\u{ad}®¯°±²³´µ¶·¸¹\u{61b}»¼½¾\u{61f}\u{6c1}\u{621}\u{622}\u{623}\u{624}\u{625}\u{626}\u{627}\u{628}\u{629}\u{62a}\u{62b}\u{62c}\u{62d}\u{62e}\u{62f}\u{630}\u{631}\u{632}\u{633}\u{634}\u{635}\u{636}×\u{637}\u{638}\u{639}\u{63a}\u{640}\u{641}\u{642}\u{643}à\u{644}â\u{645}\u{646}\u{647}\u{648}çèéêë\u{649}\u{64a}îï\u{64b}\u{64c}\u{64d}\u{64e}ô\u{64f}\u{650}÷\u{651}ù\u{652}ûü\u{200e}\u{200f}\u{6d2}"),
];

fn table(charset: u16) -> Option<&'static str> {
    TABLES.binary_search_by_key(&charset, |t| t.0).ok().map(|i| TABLES[i].1)
}

/// Decodes text in a character set that can appear on the wire.
pub fn decode_text(b: &[u8], charset: u16) -> String {
    if b.is_ascii() && !matches!(charset, AL16UTF16 | JA16EUCYEN | JA16SJISYEN) {
        return String::from_utf8_lossy(b).into_owned();
    }
    match charset {
        AL16UTF16 => String::from_utf16_lossy(&b.chunks(2).map(|c| u16::from_be_bytes([c[0], c.get(1).copied().unwrap_or(0)])).collect::<Vec<_>>()),
        UTF8 => decode_cesu8(b),
        AL32UTF8 => String::from_utf8_lossy(b).into_owned(),
        _ => match table(charset) {
            Some(t) => {
                let high: Vec<char> = t.chars().collect();
                b.iter()
                    .map(|&c| match c {
                        0..=0x7f => c as char,
                        _ => Some(high[c as usize - 0x80]).filter(|&c| c != '\0').unwrap_or(char::REPLACEMENT_CHARACTER),
                    })
                    .collect()
            }
            None => match learned(charset) {
                Some(m) => m.decode(b),
                None => String::from_utf8_lossy(b).into_owned(),
            },
        },
    }
}

/// Encodes text. Characters missing from the character set are replaced, by `?` in single-byte sets, as they are when
/// the server converts.
pub fn encode_text(s: &str, charset: u16) -> Result<Vec<u8>> {
    if charset != AL16UTF16 && plain(s, charset) {
        return Ok(s.as_bytes().to_vec());
    }
    Ok(match charset {
        AL32UTF8 => s.as_bytes().to_vec(),
        AL16UTF16 => s.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        UTF8 => encode_cesu8(s),
        _ if table(charset).is_none() && learned(charset).is_some() => learned(charset).unwrap().encode(s),
        _ => {
            let high: Vec<char> = table(charset).ok_or_else(|| Error::Convert(format!("text outside ASCII cannot be converted to database character set {charset}")))?.chars().collect();
            s.chars().map(|c| if c.is_ascii() { c as u8 } else { high.iter().position(|&h| h == c).map_or(b'?', |i| i as u8 + 0x80) }).collect()
        }
    })
}

/// Sets in which the backslash is a yen sign.
const JA16EUCYEN: u16 = 831;
const JA16SJISYEN: u16 = 834;
const ZHS32GB18030: u16 = 854;

/// Whether the text is the same bytes in all sets but UTF-16.
pub fn plain(s: &str, charset: u16) -> bool {
    s.is_ascii() && !matches!(charset, JA16EUCYEN | JA16SJISYEN)
}

/// Whether text can be converted without [`learn`].
pub fn known(charset: u16) -> bool {
    matches!(charset, AL32UTF8 | UTF8 | AL16UTF16) || table(charset).is_some() || learned(charset).is_some()
}

/// A multi-byte character set, as a server converts it.
struct Multibyte {
    id: u16,
    /// Per character below U+10000 its code as a big-endian number.
    codes: Vec<u32>,
    /// Text of the codes of one byte, and of two.
    single: Vec<Option<char>>,
    double: HashMap<u16, String>,
    /// Characters of the longer codes.
    long: HashMap<u32, char>,
    /// Codes of characters from U+10000 on.
    high: HashMap<char, u32>,
    replacement: u32,
}

/// The learned sets. They are the same for all connections and stay for the life of the process.
fn sets() -> &'static RwLock<HashMap<u16, Arc<Multibyte>>> {
    static SETS: OnceLock<RwLock<HashMap<u16, Arc<Multibyte>>>> = OnceLock::new();
    SETS.get_or_init(Default::default)
}

fn learned(charset: u16) -> Option<Arc<Multibyte>> {
    sets().read().unwrap().get(&charset).cloned()
}

/// Has the server convert every character of its character set, which takes about a second. The result is by
/// construction the same as for ordinary columns; published tables differ from Oracle's in many characters.
/// `name` selects another set than that of the database, for tests.
pub fn learn(conn: &Connection, id: u16, name: Option<&str>) -> Result<()> {
    let (to_text, to_raw) = match name {
        None => ("utl_raw.cast_to_varchar2(".to_string(), "utl_raw.cast_to_raw(:t)".to_string()),
        Some(n) => ("utl_i18n.raw_to_char(".to_string(), format!("utl_i18n.string_to_raw(:t, '{n}')")),
    };
    let cs = name.map_or(String::new(), |n| format!(", '{n}'"));
    // Blanks at the end complete the first bytes of longer codes, which would fail with ORA-29275 or ORA-01890.
    let sql = format!(
        "select n, {to_text}hextoraw(case when n < 256 then to_char(n, 'FM0X') else to_char(n, 'FM0XXX') end || '20202020'){cs}) t \
         from (select level - 1 n from dual connect by level <= 65536) where n < 256 or n >= 32768 and mod(n, 256) >= 48"
    );
    let mut m = Multibyte { id, codes: vec![0; 0x10000], single: vec![None; 256], double: HashMap::new(), long: HashMap::new(), high: HashMap::new(), replacement: b'?' as u32 };
    for row in conn.prepare(&sql).fetch_size(2000).query(&())? {
        let row = row?;
        let (n, t) = (row.get::<u32>(0)?, row.get::<Option<String>>(1)?.unwrap_or_default());
        m.add(n, &t);
    }
    let chars: Vec<char> = (2..0x10000).filter_map(char::from_u32).chain(['\u{10fffd}']).chain((0x20000..0x2fa20).filter_map(char::from_u32)).collect();
    let mut st = conn.prepare(&format!("begin :o := {to_raw}; end;"));
    for part in chars.chunks(2048) {
        // No code contains the byte 1.
        let text: String = part.iter().flat_map(|&c| [c, '\u{1}']).collect();
        let r = st.execute(&crate::named! { "t" => text, "o" => Bind::out_sized(SqlType::Raw, 32767) })?;
        let bytes: Vec<u8> = r.out("o")?;
        let codes: Vec<&[u8]> = bytes.split(|&b| b == 1).collect();
        if codes.len() != part.len() + 1 {
            return Err(Error::Convert(format!("cannot learn the database character set {id}")));
        }
        for (&c, code) in part.iter().zip(codes) {
            m.set(c, code.iter().fold(0, |n, &b| n << 8 | b as u32));
        }
    }
    // A code may stand for several characters. Which one it is read as, only the server knows.
    let codes: Vec<u32> = m.long.keys().copied().collect();
    let mut st = conn.prepare(&format!("begin :o := {to_text}:b{cs}); end;"));
    for part in codes.chunks(4096) {
        let bytes: Vec<u8> = part.iter().flat_map(|c| c.to_be_bytes().into_iter().skip_while(|&b| b == 0).chain([1])).collect();
        let r = st.execute(&crate::named! { "b" => bytes, "o" => Bind::out_sized(SqlType::Varchar, 32767) })?;
        for (&code, t) in part.iter().zip(r.out::<String>("o")?.split('\u{1}')) {
            if let Some(c) = t.chars().next() {
                m.long.insert(code, c);
            }
        }
    }
    sets().write().unwrap().insert(id, Arc::new(m));
    Ok(())
}

impl Multibyte {
    /// Takes the text of a code of one or two bytes, followed by four blanks.
    fn add(&mut self, code: u32, text: &str) {
        let Some(t) = text.strip_suffix("    ") else { return };
        let mut chars = t.chars();
        let (Some(c), rest) = (chars.next(), chars.as_str()) else { return };
        if c == char::REPLACEMENT_CHARACTER {
            return;
        }
        if code < 256 {
            if rest.is_empty() {
                self.single[code as usize] = Some(c);
            }
        } else if (rest.is_empty() || rest == "\u{304}" || rest == "\u{30c}") && self.single[code as usize >> 8].is_none() {
            self.double.insert(code as u16, t.into());
        }
    }

    /// Takes the code of a character.
    fn set(&mut self, c: char, code: u32) {
        match c as u32 {
            // Not assigned, and the first one from here on.
            0x10fffd => self.replacement = code,
            0x10000.. => {
                if code != self.replacement && self.id != ZHS32GB18030 {
                    self.high.insert(c, code);
                }
            }
            n => {
                self.codes[n as usize] = code;
                if code > 0xffff {
                    self.long.insert(code, c);
                }
            }
        }
    }

    fn encode(&self, s: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(s.len());
        for c in s.chars() {
            let code = match c as u32 {
                n @ 0..=1 => n,
                n @ 2..=0xffff => self.codes[n as usize],
                n => match self.high.get(&c) {
                    Some(&code) => code,
                    None if self.id == ZHS32GB18030 => {
                        // Counted in digits of base 10, 126, 10 and 126.
                        let n = n - 0x10000;
                        u32::from_be_bytes([0x90 + (n / 12600) as u8, 0x30 + (n / 1260 % 10) as u8, 0x81 + (n / 10 % 126) as u8, 0x30 + (n % 10) as u8])
                    }
                    None => self.replacement,
                },
            };
            let b = code.to_be_bytes();
            out.extend_from_slice(&b[b.iter().position(|&x| x != 0).unwrap_or(3)..]);
        }
        out
    }

    fn decode(&self, mut b: &[u8]) -> String {
        let mut out = String::with_capacity(b.len() * 3 / 2);
        while let Some(&lead) = b.first() {
            let n = if let Some(c) = if lead < 2 { Some(lead as char) } else { self.single[lead as usize] } {
                out.push(c);
                1
            } else if let Some((n, c)) = [4, 3].into_iter().find_map(|n| Some((n, self.long_char(b.get(..n)?)?))) {
                out.push(c);
                n
            } else if let Some(t) = b.get(..2).and_then(|b| self.double.get(&u16::from_be_bytes([b[0], b[1]]))) {
                out.push_str(t);
                2
            } else {
                out.push(char::REPLACEMENT_CHARACTER);
                // The second byte belongs to the bad code, unless it can stand alone.
                if b.get(1).is_some_and(|&x| x >= 0x80) { 2 } else { 1 }
            };
            b = &b[n..];
        }
        out
    }

    fn long_char(&self, b: &[u8]) -> Option<char> {
        let code = b.iter().fold(0, |n, &b| n << 8 | b as u32);
        self.long.get(&code).copied().or_else(|| match *b {
            [a @ 0x90..=0xe3, b @ 0x30..=0x39, c @ 0x81..=0xfe, d @ 0x30..=0x39] if self.id == ZHS32GB18030 => {
                char::from_u32(0x10000 + (a - 0x90) as u32 * 12600 + (b - 0x30) as u32 * 1260 + (c - 0x81) as u32 * 10 + (d - 0x30) as u32)
            }
            _ => None,
        })
    }
}

fn encode_cesu8(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() {
        if (c as u32) < 0x10000 {
            out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
        } else {
            for u in c.encode_utf16(&mut [0; 2]) {
                out.extend_from_slice(&[0xe0 | (*u >> 12) as u8, 0x80 | (*u >> 6 & 0x3f) as u8, 0x80 | (*u & 0x3f) as u8]);
            }
        }
    }
    out
}

/// Oracle's "UTF8" stores supplementary characters as two 3-byte surrogates.
fn decode_cesu8(b: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    let (mut units, mut i) = (Vec::new(), 0);
    while i < b.len() {
        let c = b[i];
        let at = |k| (b.get(i + k).copied().unwrap_or(0) & 0x3f) as u16;
        let (u, n) = match c {
            0..=0x7f => (c as u16, 1),
            0xc0..=0xdf => ((c as u16 & 0x1f) << 6 | at(1), 2),
            0xe0..=0xef => ((c as u16 & 0xf) << 12 | at(1) << 6 | at(2), 3),
            _ => (0xfffd, 1),
        };
        units.push(u);
        i += n;
    }
    String::from_utf16_lossy(&units)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn tables_are_complete_and_reversible() {
        for (id, t) in TABLES {
            assert_eq!(t.chars().count(), 128, "{id}");
            let s: String = t.chars().filter(|&c| c != '\0').collect();
            assert_eq!(decode_text(&encode_text(&s, *id).unwrap(), *id), s, "{id}");
        }
        assert_eq!(encode_text("a€ж", 178).unwrap(), [b'a', 0x80, b'?']);
    }

    #[test]
    fn unicode_sets() {
        for cs in [AL32UTF8, UTF8, AL16UTF16] {
            for s in ["", "abc", "ü€", "日本😀x"] {
                assert_eq!(decode_text(&encode_text(s, cs).unwrap(), cs), s);
            }
        }
        assert_eq!(encode_text("😀", UTF8).unwrap().len(), 6);
        assert!(encode_text("日", 852).is_err());
        assert_eq!(encode_text("abc", 852).unwrap(), b"abc");
    }

    /// EUC-JP in small: one, two and three bytes.
    fn small() -> Multibyte {
        let mut m = Multibyte { id: 830, codes: vec![0; 0x10000], single: vec![None; 256], double: HashMap::new(), long: HashMap::new(), high: HashMap::new(), replacement: 0xa1a9 };
        (0u32..0x80).for_each(|c| m.add(c, &format!("{}    ", c as u8 as char)));
        for (code, text) in [(0xa4a2, "あ    "), (0xc6fc, "日    "), (0x8ea2, "｢    "), (0x8fa2, "\u{fffd}    "), (0xa4a3, "あ x"), (0xa4ab, "か\u{304}    "), (0xfdfd, "𠀋    "), (0xa4, " ")] {
            m.add(code, text);
        }
        (2u32..0x80).for_each(|c| m.set(c as u8 as char, c));
        for (c, code) in [('あ', 0xa4a2), ('日', 0xc6fc), ('丂', 0x8fb0a1), ('€', 0xa1a9), ('\u{10fffd}', 0xa1a9), ('𠀋', 0xfdfd), ('𠀌', 0xa1a9)] {
            m.set(c, code);
        }
        m
    }

    /// Teaches this process a few characters of JA16EUC.
    pub(crate) fn teach_japanese() {
        sets().write().unwrap().insert(830, Arc::new(small()));
    }

    #[test]
    fn learned_sets() {
        let mut m = small();
        let b = m.encode("a日あ丂𠀋😀€\0z");
        assert_eq!(b, b"a\xc6\xfc\xa4\xa2\x8f\xb0\xa1\xfd\xfd\xa1\xa9\xa1\xa9\0z");
        assert_eq!(m.decode(b"a\xc6\xfc\xa4\xa2\x8f\xb0\xa1\xfd\xfd\0z"), "a日あ丂𠀋\0z");
        assert_eq!(m.decode(b"\xa4\xab\x8e\xa2"), "か\u{304}｢");
        // Bad and incomplete codes.
        assert_eq!(m.decode(b"\xa9\xa9a\xa9b\xa4"), "\u{fffd}a\u{fffd}b\u{fffd}");
        // Beyond U+FFFF, GB18030 is a formula.
        m.id = ZHS32GB18030;
        assert_eq!(m.encode("\u{10000}😀\u{10ffff}"), b"\x90\x30\x81\x30\x94\x39\xfc\x36\xe3\x32\x9a\x35");
        assert_eq!(m.decode(b"\x90\x30\x81\x30\x94\x39\xfc\x36\xe3\x32\x9a\x35"), "\u{10000}😀\u{10ffff}");
        teach_japanese();
        assert!(known(830) && !known(829));
        assert_eq!(decode_text(&encode_text("日あ", 830).unwrap(), 830), "日あ");
        assert!(plain("a", 830) && !plain("a", JA16SJISYEN));
    }

    /// Needs a database, given as for the tests in `tests/live.rs`.
    #[test]
    fn live_learned_sets_are_those_of_the_server() {
        let Some(c) = crate::connection::tests::live() else { return };
        let (id, version) = (c.charsets().0, c.protocol_version());
        let all: Vec<char> = (32..0x10000).filter_map(char::from_u32).filter(|c| !(0xe000..0xf900).contains(&(*c as u32))).collect();
        // The database's own set, which this client knows by itself.
        learn(&c, id, None).unwrap();
        let m = learned(id).unwrap();
        for part in all.chunks(1000) {
            let s: String = part.iter().filter(|&&c| table(id).is_none_or(|t| c.is_ascii() || t.contains(c))).collect();
            let b = encode_text(&s, id).unwrap();
            assert_eq!(m.encode(&s), b);
            assert_eq!(m.decode(&b), s);
        }
        if version < 4 || id != AL32UTF8 {
            return;
        }
        // Strings in all others, compared with what the server makes of them.
        let sets = [(829, "JA16VMS"), (830, "JA16EUC"), (831, "JA16EUCYEN"), (832, "JA16SJIS"), (834, "JA16SJISYEN"), (837, "JA16EUCTILDE"), (838, "JA16SJISTILDE"), (840, "KO16KSC5601"), (845, "KO16KSCCS"), (846, "KO16MSWIN949"), (850, "ZHS16CGB231280"), (852, "ZHS16GBK"), (854, "ZHS32GB18030"), (860, "ZHT32EUC"), (865, "ZHT16BIG5"), (867, "ZHT16MSWIN950"), (868, "ZHT16HKSCS"), (992, "ZHT16HKSCS31")];
        std::thread::scope(|s| {
            for group in sets.chunks(5) {
                let all = &all;
                s.spawn(move || {
                    let c = crate::connection::tests::live().unwrap();
                    let supplementary = ['😀', '𠀋', '𠂊', '\u{10000}', '\u{10fffd}', '𨋢'];
                    for (id, name) in group {
                        let start = std::time::Instant::now();
                        learn(&c, *id, Some(name)).unwrap();
                        let took = start.elapsed();
                        let m = learned(*id).unwrap();
                        let mut st = c.prepare("begin :r := utl_i18n.string_to_raw(:t, :cs); :u := utl_i18n.raw_to_char(:r, :cs); end;");
                        let (mut wrong, mut shown) = (0, vec![]);
                        for part in all.chunks(1000).chain([&supplementary[..]]) {
                            let t: String = part.iter().collect();
                            let r = st.execute(&crate::named! { "r" => Bind::out_sized(SqlType::Raw, 32767), "t" => t.as_str(), "cs" => *name, "u" => Bind::out_sized(SqlType::Varchar, 32767) }).unwrap();
                            let (raw, text): (Vec<u8>, String) = (r.out("r").unwrap(), r.out("u").unwrap());
                            for (a, b) in m.decode(&raw).chars().zip(text.chars()).filter(|(a, b)| a != b) {
                                wrong += 1;
                                shown.push(format!("decode {a:?} for {b:?}"));
                            }
                            if m.encode(&t) != raw || m.decode(&raw).chars().count() != text.chars().count() {
                                wrong += 1;
                                shown.push(format!("block at {:?}", part[0]));
                            }
                        }
                        println!("{name}: learned in {took:?}, {} codes, {wrong} differences {:?}", m.double.len() + m.long.len(), &shown[..shown.len().min(8)]);
                        assert_eq!(wrong, 0, "{name}");
                    }
                });
            }
        });
    }
}
