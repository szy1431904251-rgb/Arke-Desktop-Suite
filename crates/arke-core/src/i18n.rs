use crate::config::Language;

#[inline]
pub const fn tr<'a>(lang: Language, zh: &'a str, en: &'a str) -> &'a str {
    match lang {
        Language::ZhCn => zh,
        Language::EnUs => en,
    }
}
