//! Both temporary profiles and undo must preserve changes made by other controls.
use crate::Settings;

impl Settings {
    /// Revert only values still owned by the edit from `before` to `applied`.
    /// The caller can keep the live state if a conversion ever fails.
    pub fn reverting(&self, before: &Self, applied: &Self) -> Option<Self> {
        if self == applied {
            return Some(before.clone());
        }
        let mut current = serde_json::to_value(self).ok()?;
        let set = serde_json::to_value(applied).ok()?;
        let old = serde_json::to_value(before).ok()?;
        for (key, value) in current.as_object_mut()? {
            let (after, prior) = (&set[key], &old[key]);
            if after == prior {
                continue;
            }
            if value == after {
                value.clone_from(prior);
                continue;
            }
            // Merge independent slots, not individual RGB channels or positions
            // in a reordered list such as favorites.
            if !(key.starts_with("widget_")
                || matches!(
                    key.as_str(),
                    "panels"
                        | "extra_pos"
                        | "hidden"
                        | "extra"
                        | "locked"
                        | "column"
                        | "stacks"
                        | "game_servers"
                        | "scene_apps"
                        | "temp_limits"
                        | "theme_colors"
                        | "eq_gain"
                ))
            {
                continue;
            }
            if let (Some(items), Some(from), Some(to)) =
                (value.as_array_mut(), after.as_array(), prior.as_array())
            {
                for ((item, a), b) in items.iter_mut().zip(from).zip(to) {
                    if item == a {
                        item.clone_from(b);
                    }
                }
            }
        }
        let mut restored: Settings = serde_json::from_value(current).ok()?;
        restored.retain_scene_from(self);
        Some(restored)
    }
}

#[test]
fn reverting_keeps_external_colors_and_lists_but_merges_independent_slots() {
    let mut before = Settings::new(crate::Rect::new(0, 0, 1920, 1080));
    before.custom_color = [1, 2, 3];
    before.favorites = vec!["a".into(), "b".into()];
    let mut applied = before.clone();
    applied.custom_color = [4, 5, 6];
    applied.favorites.reverse();
    applied.widget_alpha[0] = 45;
    let mut live = applied.clone();
    live.custom_color[0] = 9;
    live.favorites[0] = "c".into();
    live.widget_alpha[1] = 70;
    let restored = live.reverting(&before, &applied).unwrap();
    assert_eq!(restored.custom_color, [9, 5, 6]);
    assert_eq!(restored.favorites, live.favorites);
    assert_eq!(restored.widget_alpha[0], before.widget_alpha[0]);
    assert_eq!(restored.widget_alpha[1], 70);
}
