pub(crate) fn rank(voice: &str, requested: &str) -> u8 {
    let voice = voice.replace('_', "-").to_ascii_lowercase();
    let requested = requested.replace('_', "-").to_ascii_lowercase();
    if voice == requested {
        return 4;
    }
    if (requested == "zh-cn" && voice.starts_with("zh-hans"))
        || (requested == "zh-tw" && (voice.starts_with("zh-hant") || voice == "zh-hk"))
    {
        return 3;
    }
    if voice.split('-').next() == requested.split('-').next() {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_and_region_pick_the_matching_offline_voice() {
        assert!(rank("zh_CN", "zh-CN") > rank("zh-TW", "zh-CN"));
        assert!(rank("zh-Hant-TW", "zh-TW") > rank("zh-CN", "zh-TW"));
        assert!(rank("en-US", "en") > rank("zh-CN", "en"));
        assert_eq!(rank("fr-FR", "en"), 0);
    }
}
