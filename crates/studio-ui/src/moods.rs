//! One colour and one French name per mood, shared by the narration editor, the timeline and
//! the preview (`moods.ts`).

/// The colour of a mood (`credits` for the end titles).
pub fn mood_color(mood: &str) -> &'static str {
    match mood {
        "intro" => "#8fb3ff",
        "calm" => "#6fd3c1",
        "pulse" => "#ffb35c",
        "build" => "#f6d365",
        "explosion" => "#ff6b6b",
        "suspense" => "#b58cff",
        "bright" => "#ffe9a8",
        "dark" => "#6f7fa3",
        "minimal" => "#c3c9d4",
        "finale" => "#ff9fd0",
        "credits" => "#3a4152",
        _ => "#8a93a6",
    }
}

/// The French name of a mood, when it has one.
pub fn mood_label(mood: &str) -> Option<&'static str> {
    Some(match mood {
        "intro" => "ouverture",
        "calm" => "calme",
        "pulse" => "pulsation",
        "build" => "montée",
        "explosion" => "explosion",
        "suspense" => "suspense",
        "bright" => "lumineux",
        "dark" => "sombre",
        "minimal" => "dépouillé",
        "finale" => "final",
        _ => return None,
    })
}
