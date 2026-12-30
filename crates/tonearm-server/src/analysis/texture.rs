//! Deliberately coarse evidence only. A flute and a voice can occupy the same
//! bands. A missing lyric is never a reason to call a recording instrumental.
use serde_json::{Value, json};
use tonearm_core::smart_fade::Profile;

pub(crate) fn hints(profile: &Profile, lyrics: bool, instrumental: bool) -> Value {
    let vocals = match (lyrics, instrumental) {
        (true, false) => "lyrics",
        (false, true) => "instrumentalTag",
        _ => "unknown",
    };
    let mut textures = vec![];
    if profile.rhythm >= 50 {
        textures.push("percussive");
    }
    if profile.tonal >= 45 && profile.rhythm <= 25 {
        textures.push("sustained");
    }
    if profile.bass >= 50 {
        textures.push("bassForward");
    }
    if profile.brightness >= 25 {
        textures.push("bright");
    }
    json!({"vocals":vocals,"textures":textures})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_midrange_and_conflicting_tags_do_not_identify_a_voice() {
        let mut p = Profile {
            midrange: 100,
            tonal: 60,
            ..Profile::default()
        };
        assert_eq!(
            hints(&p, false, false),
            json!({"vocals":"unknown","textures":["sustained"]})
        );
        assert_eq!(hints(&p, true, true)["vocals"], "unknown");
        assert_eq!(hints(&p, false, true)["vocals"], "instrumentalTag");
        p.rhythm = 70;
        assert_eq!(
            hints(&p, true, false),
            json!({"vocals":"lyrics","textures":["percussive"]})
        );
    }
}
