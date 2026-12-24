//! Save the World campaign profile backed by redb.
//!
//! Stores Heroes, Survivors (with personality and set bonuses), Defenders,
//! Schematics, Research, Storm Shield progress, Ventures, Expeditions, and
//! Backpack / Storage inventories. Power Level is recomputed from the roster.

use crate::db::{DbPool, VaultStore};
use crate::registry::KvTable;
use crate::{api_error, AppState};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
use project_r_shared::McpItem;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeroEntry {
    pub id: String,
    pub name: String,
    pub class: String,
    pub rarity: String,
    pub level: u32,
    pub ability: String,
    #[serde(default)]
    pub owned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SurvivorEntry {
    pub id: String,
    pub name: String,
    pub rarity: String,
    pub level: u32,
    pub personality: String,
    pub set_bonus: String,
    pub squad: String,
    #[serde(default)]
    pub is_lead: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefenderEntry {
    pub id: String,
    pub name: String,
    pub defender_type: String,
    pub rarity: String,
    pub level: u32,
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchematicEntry {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub rarity: String,
    pub level: u32,
    pub power_level: u32,
    #[serde(default)]
    pub perks: Vec<String>,
    #[serde(default)]
    pub crafted_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InventoryStack {
    pub item_id: String,
    pub name: String,
    pub kind: String,
    pub rarity: String,
    pub quantity: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StormShieldProgress {
    pub zone: String,
    pub playlists: Vec<String>,
    pub defense_level: u32,
    pub max_defense: u32,
    pub unlocked: bool,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VenturesProgress {
    pub season: String,
    pub level: u32,
    pub xp: u64,
    pub superchargers: Vec<String>,
    pub claimed_levels: Vec<u32>,
    pub unlocked_zones: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpeditionState {
    pub id: String,
    pub name: String,
    pub duration_hours: u32,
    pub heroes_assigned: Vec<String>,
    pub ready_at: Option<String>,
    pub completed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionHistoryEntry {
    pub zone: String,
    pub mission_type: String,
    pub power_level: u32,
    pub victory: bool,
    pub completed_at: String,
    pub rewards: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HeroLoadout {
    pub id: String,
    pub name: String,
    pub hero_id: String,
    #[serde(default)]
    pub support_ids: Vec<String>,
    #[serde(default)]
    pub gadget_ids: Vec<String>,
    #[serde(default)]
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StwVbucksAlert {
    pub id: String,
    pub zone: String,
    pub mission_type: String,
    pub vbucks: i64,
    pub claimed: bool,
    pub cycle: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StwDailyQuest {
    pub id: String,
    pub name: String,
    pub target: u32,
    pub progress: u32,
    pub vbucks_reward: i64,
    pub xp_reward: u64,
    pub claimed: bool,
    pub cycle: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignProfile {
    pub account_id: String,
    pub updated_at: String,
    pub power_level: u32,
    pub research_level: u32,
    pub research_points: u64,
    pub xp: u64,
    pub heroes: Vec<HeroEntry>,
    pub survivors: Vec<SurvivorEntry>,
    pub defenders: Vec<DefenderEntry>,
    pub schematics: Vec<SchematicEntry>,
    pub backpack: Vec<InventoryStack>,
    pub storage: Vec<InventoryStack>,
    pub storm_shield: Vec<StormShieldProgress>,
    pub ventures: VenturesProgress,
    pub expeditions: Vec<ExpeditionState>,
    pub mission_history: Vec<MissionHistoryEntry>,
    /// Persisted Hero Loadouts (hero + up to 5 support heroes + 2 gadgets).
    #[serde(default)]
    pub hero_loadouts: Vec<HeroLoadout>,
    #[serde(default)]
    pub active_hero_loadout_id: String,
    /// Daily Save the World V-Bucks alert missions.
    #[serde(default)]
    pub vbucks_alerts: Vec<StwVbucksAlert>,
    /// Daily Save the World quests with V-Bucks + XP rewards.
    #[serde(default)]
    pub daily_quests: Vec<StwDailyQuest>,
    #[serde(default)]
    pub daily_cycle_day: String,
}

/// Endgame and special Save the World modes served with every campaign profile.
pub fn stw_endgame_modes() -> Vec<Value> {
    vec![
        json!({
            "id": "mythic_storm_king",
            "name": "Mythic Storm King",
            "playlists": ["Playlist_Campaign_StormKing"],
            "maxPlayers": 4,
            "description": "Break the Storm King crystals, shoot the horn phases, and earn Mythic weapons."
        }),
        json!({
            "id": "dungeons",
            "name": "Dungeons",
            "playlists": ["Playlist_Campaign_Dungeons"],
            "maxPlayers": 4,
            "description": "Find keys, smash urns, activate monoliths, and defeat the mini-bosses and boss."
        }),
        json!({
            "id": "frostnite",
            "name": "Frostnite",
            "playlists": ["Playlist_Campaign_Frostnite"],
            "maxPlayers": 4,
            "description": "Survive escalating waves while keeping the burner fueled."
        }),
        json!({
            "id": "survive_the_horde",
            "name": "Survive the Horde",
            "playlists": ["Playlist_Campaign_Frostnite", "Playlist_HordeRush"],
            "maxPlayers": 4,
            "description": "Endurance wave defense with limited builds and shared BluGlo."
        }),
        json!({
            "id": "hit_the_road",
            "name": "Hit the Road",
            "playlists": ["Playlist_Campaign_Frostnite"],
            "maxPlayers": 4,
            "description": "Escort the van through a timed desert run with RNG loadouts."
        }),
        json!({
            "id": "ventures",
            "name": "Ventures",
            "playlists": ["Playlist_Campaign_Ventures"],
            "maxPlayers": 4,
            "description": "Seasonal progression with modifiers, quests, and Supercharger rewards."
        }),
        json!({
            "id": "storm_shield_defense",
            "name": "Storm Shield Defense",
            "playlists": [
                "Playlist_Campaign_Stonewood",
                "Playlist_Campaign_Plankerton",
                "Playlist_Campaign_CannyValley",
                "Playlist_Campaign_TwinePeaks"
            ],
            "maxPlayers": 4,
            "description": "Defend your Storm Shield amplifier through 10 defenses in each zone."
        }),
    ]
}

fn rarity_mult(rarity: &str) -> f64 {
    match rarity.to_ascii_lowercase().as_str() {
        "common" => 1.0,
        "uncommon" => 1.15,
        "rare" => 1.35,
        "epic" => 1.6,
        "legendary" => 1.95,
        "mythic" => 2.3,
        _ => 1.35,
    }
}

fn default_stw_alerts() -> Vec<StwVbucksAlert> {
    vec![
        StwVbucksAlert {
            id: "alert_stonewood_vbucks".to_string(),
            zone: "Stonewood".to_string(),
            mission_type: "Any".to_string(),
            vbucks: 50,
            claimed: false,
            cycle: 0,
        },
        StwVbucksAlert {
            id: "alert_plankerton_vbucks".to_string(),
            zone: "Plankerton".to_string(),
            mission_type: "Any".to_string(),
            vbucks: 75,
            claimed: false,
            cycle: 0,
        },
        StwVbucksAlert {
            id: "alert_twine_vbucks".to_string(),
            zone: "TwinePeaks".to_string(),
            mission_type: "Any".to_string(),
            vbucks: 100,
            claimed: false,
            cycle: 0,
        },
    ]
}

fn default_stw_daily_quests() -> Vec<StwDailyQuest> {
    vec![
        StwDailyQuest {
            id: "stw_daily_any_mission".to_string(),
            name: "Complete 3 Save the World missions".to_string(),
            target: 3,
            progress: 0,
            vbucks_reward: 100,
            xp_reward: 10_000,
            claimed: false,
            cycle: 0,
        },
        StwDailyQuest {
            id: "stw_daily_storm_shield".to_string(),
            name: "Complete a Storm Shield Defense".to_string(),
            target: 1,
            progress: 0,
            vbucks_reward: 150,
            xp_reward: 15_000,
            claimed: false,
            cycle: 0,
        },
        StwDailyQuest {
            id: "stw_daily_venture_dungeon".to_string(),
            name: "Complete a Ventures, Dungeon or Storm King mission".to_string(),
            target: 1,
            progress: 0,
            vbucks_reward: 75,
            xp_reward: 12_000,
            claimed: false,
            cycle: 0,
        },
    ]
}

fn payload_str<'a>(payload: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| {
        payload
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    })
}

fn payload_str_vec(payload: &Value, keys: &[&str]) -> Option<Vec<String>> {
    let value = keys.iter().find_map(|key| payload.get(*key))?;
    let items = value.as_array()?;
    Some(
        items
            .iter()
            .filter_map(|item| item.as_str().map(|s| s.trim().to_string()))
            .filter(|item| !item.is_empty())
            .collect(),
    )
}

impl CampaignProfile {
    /// Fill in new fields for older persisted campaign profiles and ensure an
    /// active Hero Loadout, V-Bucks alerts, and daily quests always exist.
    pub fn ensure_defaults(&mut self) {
        if self.hero_loadouts.is_empty() {
            let hero_id = self
                .heroes
                .iter()
                .find(|hero| hero.owned)
                .or_else(|| self.heroes.first())
                .map(|hero| hero.id.clone())
                .unwrap_or_else(|| "Hero_Outlander_EnforcerGrizzly".to_string());
            let support_ids: Vec<String> = self
                .heroes
                .iter()
                .filter(|hero| hero.owned && !hero.id.eq_ignore_ascii_case(&hero_id))
                .take(5)
                .map(|hero| hero.id.clone())
                .collect();
            self.hero_loadouts.push(HeroLoadout {
                id: "loadout_1".to_string(),
                name: "Main Loadout".to_string(),
                hero_id,
                support_ids,
                gadget_ids: vec![
                    "Gadget_HoverTurret".to_string(),
                    "Gadget_HealingPad".to_string(),
                ],
                active: true,
            });
        }
        if self.hero_loadouts.iter().all(|loadout| !loadout.active) {
            if let Some(first) = self.hero_loadouts.first_mut() {
                first.active = true;
            }
        }
        if self.active_hero_loadout_id.is_empty()
            || !self
                .hero_loadouts
                .iter()
                .any(|loadout| loadout.id == self.active_hero_loadout_id)
        {
            self.active_hero_loadout_id = self
                .hero_loadouts
                .iter()
                .find(|loadout| loadout.active)
                .or_else(|| self.hero_loadouts.first())
                .map(|loadout| loadout.id.clone())
                .unwrap_or_else(|| "loadout_1".to_string());
        }
        if self.vbucks_alerts.is_empty() {
            self.vbucks_alerts = default_stw_alerts();
        }
        if self.daily_quests.is_empty() {
            self.daily_quests = default_stw_daily_quests();
        }
        if self.daily_cycle_day.trim().is_empty() {
            self.daily_cycle_day = Utc::now().format("%Y-%m-%d").to_string();
        }
    }

    /// Reset STW V-Bucks alerts and daily quests when the UTC day rolls over.
    pub fn reset_daily_cycle(&mut self, day: &str) -> bool {
        if self.daily_cycle_day == day {
            return false;
        }
        self.daily_cycle_day = day.to_string();
        for alert in &mut self.vbucks_alerts {
            alert.claimed = false;
            alert.cycle = alert.cycle.saturating_add(1);
        }
        for quest in &mut self.daily_quests {
            quest.claimed = false;
            quest.progress = 0;
            quest.cycle = quest.cycle.saturating_add(1);
        }
        true
    }

    /// Assign/save a Hero Loadout (`AssignHeroToLoadout`, `SetHeroLoadout`,
    /// `SetActiveHeroLoadout`, `AssignHeroToAll`).
    pub fn set_hero_loadout(&mut self, payload: &Value) -> Result<Value, String> {
        let requested_id = payload_str(payload, &["loadoutId", "loadout_id", "id"]);
        let target_id = requested_id.map(str::to_string).unwrap_or_else(|| {
            if self.active_hero_loadout_id.trim().is_empty() {
                "loadout_1".to_string()
            } else {
                self.active_hero_loadout_id.clone()
            }
        });
        let hero_id =
            payload_str(payload, &["heroId", "hero_id", "commanderId", "hero"]).map(str::to_string);
        if let Some(id) = &hero_id {
            let Some(hero) = self.heroes.iter().find(|h| h.id.eq_ignore_ascii_case(id)) else {
                return Err(format!("Hero {id} is not owned in this campaign profile."));
            };
            if !hero.owned {
                return Err(format!("Hero {id} is not owned."));
            }
        }
        let support_ids = payload_str_vec(
            payload,
            &[
                "supportIds",
                "support_ids",
                "supportHeroIds",
                "supportHeroes",
                "supports",
            ],
        );
        if let Some(supports) = &support_ids {
            for id in supports {
                let Some(hero) = self.heroes.iter().find(|h| h.id.eq_ignore_ascii_case(id)) else {
                    return Err(format!("Support hero {id} is not owned."));
                };
                if !hero.owned {
                    return Err(format!("Support hero {id} is not owned."));
                }
            }
        }
        let gadget_ids = payload_str_vec(payload, &["gadgetIds", "gadget_ids", "gadgets"]);
        let name = payload_str(payload, &["name", "loadoutName", "label"]).map(str::to_string);
        let activate = payload
            .get("active")
            .or_else(|| payload.get("setActive"))
            .or_else(|| payload.get("equip"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || requested_id.is_some() && self.hero_loadouts.iter().all(|l| l.id != target_id);
        let index = self.hero_loadouts.iter().position(|l| l.id == target_id);
        let default_hero = hero_id.clone().or_else(|| {
            self.heroes
                .iter()
                .find(|h| h.owned)
                .or_else(|| self.heroes.first())
                .map(|h| h.id.clone())
        });
        if let Some(idx) = index {
            let loadout = &mut self.hero_loadouts[idx];
            if let Some(id) = hero_id.clone() {
                loadout.hero_id = id;
            }
            if let Some(supports) = support_ids.clone() {
                let mut seen = std::collections::BTreeSet::new();
                loadout.support_ids = supports
                    .into_iter()
                    .filter(|id| {
                        !id.eq_ignore_ascii_case(&loadout.hero_id)
                            && seen.insert(id.to_ascii_lowercase())
                    })
                    .take(5)
                    .collect();
            }
            if let Some(gadgets) = gadget_ids.clone() {
                loadout.gadget_ids = gadgets.into_iter().take(2).collect();
            }
            if let Some(name) = name.clone() {
                loadout.name = name;
            }
        } else {
            let Some(hero) = default_hero else {
                return Err("No owned hero is available for this loadout.".to_string());
            };
            let supports: Vec<String> = support_ids
                .unwrap_or_default()
                .into_iter()
                .filter(|id| !id.eq_ignore_ascii_case(&hero))
                .take(5)
                .collect();
            self.hero_loadouts.push(HeroLoadout {
                id: target_id.clone(),
                name: name.unwrap_or_else(|| format!("Loadout {}", self.hero_loadouts.len() + 1)),
                hero_id: hero,
                support_ids: supports,
                gadget_ids: gadget_ids.unwrap_or_default().into_iter().take(2).collect(),
                active: false,
            });
        }
        if activate || self.active_hero_loadout_id.trim().is_empty() {
            for loadout in &mut self.hero_loadouts {
                loadout.active = loadout.id == target_id;
            }
            self.active_hero_loadout_id = target_id.clone();
        }
        if self.active_hero_loadout_id.trim().is_empty() {
            self.active_hero_loadout_id = target_id.clone();
        }
        self.updated_at = Utc::now().to_rfc3339();
        self.recompute_power_level();
        let loadout = self
            .hero_loadouts
            .iter()
            .find(|l| l.id == target_id)
            .cloned();
        Ok(json!({
            "heroLoadout": loadout,
            "activeHeroLoadoutId": self.active_hero_loadout_id,
            "heroLoadouts": self.hero_loadouts,
        }))
    }

    /// Assign a Survivor to a squad (and optionally make them squad lead).
    pub fn assign_survivor(&mut self, payload: &Value) -> Result<Value, String> {
        let survivor_id = payload_str(payload, &["survivorId", "survivor_id", "id", "templateId"])
            .ok_or_else(|| "survivorId is required.".to_string())?;
        let squad = payload_str(payload, &["squad", "squadName"]).map(str::to_string);
        let is_lead = payload
            .get("isLead")
            .or_else(|| payload.get("is_lead"))
            .or_else(|| payload.get("lead"))
            .and_then(Value::as_bool);
        let Some(idx) = self.survivors.iter().position(|s| {
            s.id.eq_ignore_ascii_case(survivor_id) || s.name.eq_ignore_ascii_case(survivor_id)
        }) else {
            return Err(format!(
                "Survivor {survivor_id} is not in your campaign profile."
            ));
        };
        if let Some(squad) = &squad {
            let normalized = match squad.to_ascii_lowercase().as_str() {
                "fortitude" => "Fortitude",
                "offense" | "offence" => "Offense",
                "resistance" => "Resistance",
                "tech" | "engineering" => "Tech",
                _ => return Err(format!("Unknown survivor squad '{squad}'.")),
            };
            self.survivors[idx].squad = normalized.to_string();
        }
        if let Some(lead) = is_lead {
            self.survivors[idx].is_lead = lead;
        }
        self.updated_at = Utc::now().to_rfc3339();
        self.recompute_power_level();
        let survivor = self.survivors[idx].clone();
        Ok(json!({
            "survivor": survivor,
            "survivors": self.survivors,
            "powerLevel": self.power_level,
        }))
    }

    /// Claim a completed STW daily quest (V-Bucks + XP).
    pub fn claim_daily_quest(&mut self, quest_id: &str) -> Result<Value, String> {
        let Some(quest) = self
            .daily_quests
            .iter_mut()
            .find(|q| q.id.eq_ignore_ascii_case(quest_id))
        else {
            return Err(format!("STW daily quest {quest_id} not found."));
        };
        if quest.claimed {
            return Err(format!("STW daily quest {quest_id} was already claimed."));
        }
        if quest.progress < quest.target {
            return Err(format!(
                "STW daily quest {quest_id} is not complete ({}/{}).",
                quest.progress, quest.target
            ));
        }
        quest.claimed = true;
        quest.cycle = quest.cycle.saturating_add(1);
        let reward = json!({
            "questId": quest.id,
            "name": quest.name,
            "vbucks": quest.vbucks_reward,
            "xp": quest.xp_reward,
            "cycle": quest.cycle,
        });
        self.updated_at = Utc::now().to_rfc3339();
        Ok(reward)
    }

    /// Recompute Power Level and FORT stats from heroes, survivors, and research.
    pub fn recompute_power_level(&mut self) -> u32 {
        let research = (self.research_level.min(120) as f64) * 1.35;
        let mut fort = [0.0_f64; 4]; // Fortitude, Offense, Resistance, Tech
        let mut squad_counts: BTreeMap<(String, String, bool), usize> = BTreeMap::new();
        for s in &self.survivors {
            let power = (f64::from(s.level.max(1)) * rarity_mult(&s.rarity)) / 10.0;
            let idx = match s.squad.to_ascii_lowercase().as_str() {
                "fortitude" => 0,
                "offense" => 1,
                "resistance" => 2,
                "tech" | "engineering" => 3,
                _ => 0,
            };
            let lead_bonus = if s.is_lead { 1.6 } else { 1.0 };
            fort[idx] += power * lead_bonus;
            *squad_counts
                .entry((s.squad.clone(), s.personality.clone(), s.is_lead))
                .or_insert(0) += 1;
            *squad_counts
                .entry((s.squad.clone(), s.set_bonus.clone(), s.is_lead))
                .or_insert(0) += 0;
        }
        // Set bonuses: every two matching set-bonus survivors in the same squad add stat power.
        let mut set_bonus = [0.0_f64; 4];
        let mut personality_bonus = [0.0_f64; 4];
        for s in &self.survivors {
            if s.is_lead {
                continue;
            }
            let idx = match s.squad.to_ascii_lowercase().as_str() {
                "fortitude" => 0,
                "offense" => 1,
                "resistance" => 2,
                "tech" | "engineering" => 3,
                _ => 0,
            };
            let same_set = self
                .survivors
                .iter()
                .filter(|o| {
                    !o.is_lead
                        && o.squad.eq_ignore_ascii_case(&s.squad)
                        && o.set_bonus.eq_ignore_ascii_case(&s.set_bonus)
                })
                .count();
            let same_personality = self
                .survivors
                .iter()
                .filter(|o| {
                    !o.is_lead
                        && o.squad.eq_ignore_ascii_case(&s.squad)
                        && o.personality.eq_ignore_ascii_case(&s.personality)
                })
                .count();
            if same_set >= 2 {
                set_bonus[idx] += 1.5;
            }
            if same_personality >= 2 {
                personality_bonus[idx] += 1.0;
            }
        }
        let mut total = 0.0;
        for i in 0..4 {
            fort[i] = 10.0 + research + fort[i] * 2.2 + set_bonus[i] + personality_bonus[i];
            total += fort[i];
        }
        let hero_bonus: f64 = self
            .heroes
            .iter()
            .filter(|h| h.owned)
            .map(|h| f64::from(h.level.max(1)) * rarity_mult(&h.rarity) / 20.0)
            .sum();
        let power = (5.0 + total / 16.0 + hero_bonus).clamp(1.0, 160.0).round();
        self.power_level = power as u32;
        self.power_level
    }

    /// Claim the Supercharger for a Ventures level if the XP already covers it.
    pub fn claim_venture_level(&mut self, level: u32) -> Result<String, String> {
        let computed = ventures_level_from_xp(self.ventures.xp);
        if level == 0 || level > computed {
            return Err(format!(
                "Ventures level {level} is not reached yet (current level {computed})."
            ));
        }
        if self.ventures.claimed_levels.contains(&level) {
            return Err(format!("Ventures level {level} reward already claimed."));
        }
        let kind = match level % 4 {
            0 => "Weapon",
            1 => "Hero",
            2 => "Trap",
            _ => "Survivor",
        };
        let reward = format!("Supercharger_{kind}_{level}");
        self.ventures.claimed_levels.push(level);
        self.ventures.level = computed;
        self.ventures.superchargers.push(reward.clone());
        Ok(reward)
    }

    /// Apply a finished mission and return the reward summary.
    pub fn apply_mission(
        &mut self,
        zone: &str,
        mission_type: &str,
        power_level: u32,
        victory: bool,
    ) -> Value {
        let now = Utc::now().to_rfc3339();
        let mut xp_gain = 0u64;
        let mut gold_gain = 0u32;
        let today = Utc::now().format("%Y-%m-%d").to_string();
        self.reset_daily_cycle(&today);
        let mut notes: Vec<String> = Vec::new();
        let mut alerts_completed: Vec<Value> = Vec::new();
        let mut vbucks_alert_reward = 0i64;
        let zone_key = zone.to_ascii_lowercase();
        let kind_key = mission_type.to_ascii_lowercase();
        let is_defense = kind_key.contains("stormshield")
            || kind_key.contains("storm_shield")
            || kind_key.contains("defense")
            || kind_key.contains("defence");

        if victory {
            xp_gain = 25_000 + u64::from(power_level.min(160)) * 600;
            gold_gain = 60 + power_level;
            if is_defense {
                if let Some(ss) = self
                    .storm_shield
                    .iter_mut()
                    .find(|s| s.zone.eq_ignore_ascii_case(zone))
                {
                    if ss.unlocked && ss.defense_level < ss.max_defense {
                        ss.defense_level += 1;
                        notes.push(format!(
                            "{} Storm Shield Defense {}/{} complete.",
                            ss.zone, ss.defense_level, ss.max_defense
                        ));
                        if ss.defense_level >= ss.max_defense {
                            ss.completed = true;
                        }
                    } else if ss.defense_level >= ss.max_defense {
                        notes.push(format!(
                            "{} Storm Shield is already at defense 10/10.",
                            ss.zone
                        ));
                    } else {
                        notes.push(format!("{} Storm Shield is still locked.", ss.zone));
                    }
                }
                // Unlock the next zone after a completed zone.
                let order = ["Stonewood", "Plankerton", "CannyValley", "TwinePeaks"];
                if let Some(pos) = order.iter().position(|z| z.eq_ignore_ascii_case(zone)) {
                    if pos + 1 < order.len() {
                        let next = order[pos + 1];
                        let prev_done = self
                            .storm_shield
                            .iter()
                            .find(|s| s.zone.eq_ignore_ascii_case(zone))
                            .map(|s| s.completed)
                            .unwrap_or(false);
                        if prev_done {
                            if let Some(next_ss) = self
                                .storm_shield
                                .iter_mut()
                                .find(|s| s.zone.eq_ignore_ascii_case(next))
                            {
                                if !next_ss.unlocked {
                                    next_ss.unlocked = true;
                                    notes.push(format!("{next} zone unlocked."));
                                }
                            }
                        }
                    }
                }
            }
            if zone_key.contains("ventures") || kind_key.contains("venture") {
                let xp = u64::from(power_level.max(20)) * 1_500;
                self.ventures.xp += xp;
                self.ventures.level = ventures_level_from_xp(self.ventures.xp);
                notes.push(format!(
                    "Ventures XP +{xp} (level {}).",
                    self.ventures.level
                ));
            }
            if kind_key.contains("stormking") || kind_key.contains("storm_king") {
                notes.push(
                    "Mythic Storm King defeated. A Mythic schematic cache is available."
                        .to_string(),
                );
            }
            if kind_key.contains("dungeon") {
                notes.push("Dungeon cleared. Gold and evolution materials awarded.".to_string());
            }
            self.xp += xp_gain;
            // Materials go into backpack storage as stacks.
            add_stack(
                &mut self.backpack,
                "Item:BluGlo",
                "BluGlo",
                "resource",
                "rare",
                25,
            );
            add_stack(
                &mut self.backpack,
                "Item:OreCopper",
                "Copper Ore",
                "resource",
                "common",
                120,
            );
            add_stack(
                &mut self.backpack,
                "Item:Powder",
                "Blast Powder",
                "resource",
                "uncommon",
                60,
            );

            // STW V-Bucks alerts: completing a mission in the alert's zone
            // completes the alert. V-Bucks are credited to the shared vault by
            // the caller (HTTP/MCP/game-server reward path).
            for alert in &mut self.vbucks_alerts {
                if !alert.claimed && alert.zone.eq_ignore_ascii_case(zone.trim()) {
                    alert.claimed = true;
                    vbucks_alert_reward = vbucks_alert_reward.saturating_add(alert.vbucks);
                    notes.push(format!(
                        "V-Bucks alert {} completed: +{} V-Bucks.",
                        alert.id, alert.vbucks
                    ));
                    alerts_completed.push(json!({
                        "id": alert.id,
                        "zone": alert.zone,
                        "missionType": alert.mission_type,
                        "vbucks": alert.vbucks,
                    }));
                }
            }
            // Daily quests progress from human STW missions.
            let venture_or_dungeon = zone_key.contains("ventures")
                || kind_key.contains("venture")
                || kind_key.contains("dungeon")
                || kind_key.contains("stormking")
                || kind_key.contains("storm_king");
            for quest in &mut self.daily_quests {
                if quest.claimed || quest.progress >= quest.target {
                    continue;
                }
                let delta = match quest.id.as_str() {
                    "stw_daily_any_mission" => 1,
                    "stw_daily_storm_shield" => u32::from(is_defense),
                    "stw_daily_venture_dungeon" => u32::from(venture_or_dungeon),
                    _ => 1,
                };
                quest.progress = (quest.progress + delta).min(quest.target);
                if quest.progress >= quest.target {
                    notes.push(format!(
                        "STW daily quest '{}' ready to claim (+{} V-Bucks).",
                        quest.name, quest.vbucks_reward
                    ));
                }
            }
        } else {
            notes.push("Mission failed. No rewards granted; progress kept.".to_string());
        }

        let rewards = json!({
            "victory": victory,
            "xp": xp_gain,
            "goldBars": gold_gain,
            "notes": notes,
            "vbucksReward": vbucks_alert_reward,
            "alertsCompleted": alerts_completed,
            "dailyQuests": self.daily_quests,
        });
        self.mission_history.insert(
            0,
            MissionHistoryEntry {
                zone: zone.to_string(),
                mission_type: mission_type.to_string(),
                power_level,
                victory,
                completed_at: now,
                rewards: rewards.clone(),
            },
        );
        if self.mission_history.len() > 200 {
            self.mission_history.truncate(200);
        }
        rewards
    }

    /// Craft a schematic and add the crafted item to the backpack.
    pub fn craft_schematic(&mut self, schematic_id: &str) -> Result<Value, String> {
        let Some(schematic) = self
            .schematics
            .iter_mut()
            .find(|s| s.id.eq_ignore_ascii_case(schematic_id))
            .cloned()
        else {
            return Err(format!(
                "Schematic {schematic_id} is not in your campaign profile."
            ));
        };
        // Simple material check: one stack of Blast Powder per craft.
        let powder = self
            .backpack
            .iter()
            .find(|s| s.item_id.eq_ignore_ascii_case("Item:Powder"))
            .map(|s| s.quantity)
            .unwrap_or(0);
        if powder < 10 {
            return Err(format!(
                "Not enough Blast Powder to craft {} (need 10, have {powder}).",
                schematic.name
            ));
        }
        if let Some(stack) = self
            .backpack
            .iter_mut()
            .find(|s| s.item_id.eq_ignore_ascii_case("Item:Powder"))
        {
            stack.quantity -= 10;
        }
        if let Some(found) = self
            .schematics
            .iter_mut()
            .find(|s| s.id.eq_ignore_ascii_case(schematic_id))
        {
            found.crafted_count += 1;
        }
        let stack_id = format!("Crafted:{}", schematic.id);
        let kind = if schematic.kind == "trap" {
            "trap"
        } else {
            "weapon"
        };
        add_stack(
            &mut self.backpack,
            &stack_id,
            &schematic.name,
            kind,
            &schematic.rarity.clone(),
            1,
        );
        Ok(json!({
            "crafted": schematic.id,
            "name": schematic.name,
            "powerLevel": schematic.power_level,
            "backpackStack": stack_id,
        }))
    }

    /// `CraftWorldItem` MCP operation: craft a weapon or trap schematic into
    /// the shared campaign backpack.
    pub fn craft_world_item(&mut self, payload: &Value) -> Result<Value, String> {
        let raw = payload_str(
            payload,
            &[
                "schematicId",
                "schematic_id",
                "recipeId",
                "recipe_id",
                "itemId",
                "templateId",
                "id",
            ],
        )
        .ok_or_else(|| "schematicId is required for CraftWorldItem.".to_string())?;
        let cleaned = raw
            .trim_start_matches("Schematic:")
            .trim_start_matches("Recipes:")
            .trim_start_matches("schematic:");
        let Some(schematic) = self
            .schematics
            .iter()
            .find(|s| {
                s.id.eq_ignore_ascii_case(cleaned)
                    || s.id.eq_ignore_ascii_case(raw)
                    || s.name.eq_ignore_ascii_case(cleaned)
            })
            .cloned()
        else {
            return Err(format!("Schematic {raw} is not in your campaign profile."));
        };
        let mut crafted = self.craft_schematic(&schematic.id)?;
        let count = payload
            .get("count")
            .or_else(|| payload.get("quantity"))
            .and_then(Value::as_u64)
            .unwrap_or(1)
            .clamp(1, 10) as u32;
        for _ in 1..count {
            match self.craft_schematic(&schematic.id) {
                Ok(_) => {}
                Err(_) => break,
            }
        }
        if let Some(obj) = crafted.as_object_mut() {
            obj.insert("source".to_string(), json!("CraftWorldItem"));
            obj.insert("count".to_string(), json!(count));
            obj.insert("backpack".to_string(), json!(self.backpack));
            obj.insert(
                "craftedCount".to_string(),
                json!(self
                    .schematics
                    .iter()
                    .find(|s| s.id.eq_ignore_ascii_case(&schematic.id))
                    .map(|s| s.crafted_count)
                    .unwrap_or(0)),
            );
        }
        self.updated_at = Utc::now().to_rfc3339();
        Ok(crafted)
    }
}

fn add_stack(
    list: &mut Vec<InventoryStack>,
    item_id: &str,
    name: &str,
    kind: &str,
    rarity: &str,
    quantity: u32,
) {
    if let Some(existing) = list.iter_mut().find(|s| s.item_id == item_id) {
        existing.quantity = existing.quantity.saturating_add(quantity);
        return;
    }
    list.push(InventoryStack {
        item_id: item_id.to_string(),
        name: name.to_string(),
        kind: kind.to_string(),
        rarity: rarity.to_string(),
        quantity,
    });
}

pub fn ventures_level_from_xp(xp: u64) -> u32 {
    // 50,000 XP per Ventures level, capped at 50.
    ((xp / 50_000) as u32 + 1).min(50)
}

pub fn default_campaign_profile(account_id: &str) -> CampaignProfile {
    let hero =
        |id: &str, name: &str, class: &str, rarity: &str, level: u32, ability: &str| HeroEntry {
            id: id.to_string(),
            name: name.to_string(),
            class: class.to_string(),
            rarity: rarity.to_string(),
            level,
            ability: ability.to_string(),
            owned: true,
        };
    let survivor = |id: &str,
                    name: &str,
                    rarity: &str,
                    level: u32,
                    personality: &str,
                    set_bonus: &str,
                    squad: &str,
                    is_lead: bool| SurvivorEntry {
        id: id.to_string(),
        name: name.to_string(),
        rarity: rarity.to_string(),
        level,
        personality: personality.to_string(),
        set_bonus: set_bonus.to_string(),
        squad: squad.to_string(),
        is_lead,
    };
    let mut profile = CampaignProfile {
        account_id: account_id.to_string(),
        updated_at: Utc::now().to_rfc3339(),
        power_level: 1,
        research_level: 60,
        research_points: 250_000,
        xp: 1_500_000,
        heroes: vec![
            hero(
                "Hero_Outlander_EnforcerGrizzly",
                "Enforcer Grizzly",
                "Outlander",
                "legendary",
                130,
                "Teddy",
            ),
            hero(
                "Hero_Soldier_SergeantWinter",
                "Sergeant Winter",
                "Soldier",
                "legendary",
                130,
                "Shockwave",
            ),
            hero(
                "Hero_Ninja_DragonScorch",
                "Dragon Scorch",
                "Ninja",
                "legendary",
                130,
                "Dragon Slash",
            ),
            hero(
                "Hero_Soldier_Centurion",
                "Centurion",
                "Soldier",
                "epic",
                106,
                "Going Commando",
            ),
            hero(
                "Hero_Constructor_PowerBASEKnox",
                "Power BASE Knox",
                "Constructor",
                "legendary",
                130,
                "BASE",
            ),
            hero(
                "Hero_Outlander_FragmentFlurryJess",
                "Fragment Flurry Jess",
                "Outlander",
                "legendary",
                106,
                "Teddy",
            ),
        ],
        survivors: vec![
            // Fortitude
            survivor(
                "Survivor_Fortitude_Lead",
                "Izza",
                "mythic",
                130,
                "Analytical",
                "Trap Durability",
                "Fortitude",
                true,
            ),
            survivor(
                "Survivor_Fortitude_1",
                "Kyle",
                "legendary",
                130,
                "Cooperative",
                "Trap Durability",
                "Fortitude",
                false,
            ),
            survivor(
                "Survivor_Fortitude_2",
                "Jill",
                "legendary",
                130,
                "Cooperative",
                "Trap Durability",
                "Fortitude",
                false,
            ),
            survivor(
                "Survivor_Fortitude_3",
                "Marcus",
                "epic",
                106,
                "Pragmatic",
                "Health",
                "Fortitude",
                false,
            ),
            // Offense
            survivor(
                "Survivor_Offense_Lead",
                "Rex",
                "mythic",
                130,
                "Competitive",
                "Ranged Damage",
                "Offense",
                true,
            ),
            survivor(
                "Survivor_Offense_1",
                "Alisha",
                "legendary",
                130,
                "Competitive",
                "Ranged Damage",
                "Offense",
                false,
            ),
            survivor(
                "Survivor_Offense_2",
                "Dennis",
                "legendary",
                130,
                "Competitive",
                "Ranged Damage",
                "Offense",
                false,
            ),
            survivor(
                "Survivor_Offense_3",
                "Eve",
                "epic",
                106,
                "Adventurous",
                "Melee Damage",
                "Offense",
                false,
            ),
            // Resistance
            survivor(
                "Survivor_Resistance_Lead",
                "Penny",
                "mythic",
                130,
                "Dependable",
                "Shield Regeneration",
                "Resistance",
                true,
            ),
            survivor(
                "Survivor_Resistance_1",
                "Jess",
                "legendary",
                130,
                "Dependable",
                "Shield Regeneration",
                "Resistance",
                false,
            ),
            survivor(
                "Survivor_Resistance_2",
                "Aiden",
                "legendary",
                130,
                "Dependable",
                "Shield Regeneration",
                "Resistance",
                false,
            ),
            survivor(
                "Survivor_Resistance_3",
                "Sarah",
                "epic",
                106,
                "Dreamer",
                "Health",
                "Resistance",
                false,
            ),
            // Tech
            survivor(
                "Survivor_Tech_Lead",
                "Loki",
                "mythic",
                130,
                "Inventive",
                "Ability Damage",
                "Tech",
                true,
            ),
            survivor(
                "Survivor_Tech_1",
                "Harper",
                "legendary",
                130,
                "Inventive",
                "Ability Damage",
                "Tech",
                false,
            ),
            survivor(
                "Survivor_Tech_2",
                "AC",
                "legendary",
                130,
                "Inventive",
                "Ability Damage",
                "Tech",
                false,
            ),
            survivor(
                "Survivor_Tech_3",
                "Southie",
                "epic",
                106,
                "Curious",
                "Trap Damage",
                "Tech",
                false,
            ),
        ],
        defenders: vec![
            DefenderEntry {
                id: "Defender_Bruiser_1".to_string(),
                name: "Bruiser Defender".to_string(),
                defender_type: "Bruiser".to_string(),
                rarity: "legendary".to_string(),
                level: 130,
                active: false,
            },
            DefenderEntry {
                id: "Defender_Rifleman_1".to_string(),
                name: "Rifleman Defender".to_string(),
                defender_type: "Marksman".to_string(),
                rarity: "legendary".to_string(),
                level: 130,
                active: false,
            },
            DefenderEntry {
                id: "Defender_Pistol_1".to_string(),
                name: "Pistol Defender".to_string(),
                defender_type: "Gunslinger".to_string(),
                rarity: "epic".to_string(),
                level: 106,
                active: false,
            },
            DefenderEntry {
                id: "Defender_Shotgun_1".to_string(),
                name: "Shotgun Defender".to_string(),
                defender_type: "Guardian".to_string(),
                rarity: "epic".to_string(),
                level: 106,
                active: false,
            },
            DefenderEntry {
                id: "Defender_Sniper_1".to_string(),
                name: "Sniper Defender".to_string(),
                defender_type: "Sentinel".to_string(),
                rarity: "legendary".to_string(),
                level: 130,
                active: false,
            },
        ],
        schematics: vec![
            SchematicEntry {
                id: "Schematic_WID_Assault_Nocturno".to_string(),
                name: "Nocturno".to_string(),
                kind: "weapon".to_string(),
                rarity: "mythic".to_string(),
                level: 50,
                power_level: 144,
                perks: vec![
                    "Crit Damage".into(),
                    "Crit Rating".into(),
                    "Elemental: Energy".into(),
                ],
                crafted_count: 0,
            },
            SchematicEntry {
                id: "Schematic_WID_Sword_SpectralBlade".to_string(),
                name: "Spectral Blade".to_string(),
                kind: "weapon".to_string(),
                rarity: "mythic".to_string(),
                level: 50,
                power_level: 144,
                perks: vec!["Attack Speed".into(), "Life Leech".into()],
                crafted_count: 0,
            },
            SchematicEntry {
                id: "Schematic_TID_Trap_WallDarts".to_string(),
                name: "Wall Darts".to_string(),
                kind: "trap".to_string(),
                rarity: "legendary".to_string(),
                level: 50,
                power_level: 144,
                perks: vec!["Reload Speed".into(), "Durability".into()],
                crafted_count: 0,
            },
            SchematicEntry {
                id: "Schematic_TID_Trap_CeilingZapper".to_string(),
                name: "Ceiling Zapper".to_string(),
                kind: "trap".to_string(),
                rarity: "legendary".to_string(),
                level: 50,
                power_level: 144,
                perks: vec!["Damage".into(), "Crit Rating".into()],
                crafted_count: 0,
            },
        ],
        backpack: vec![
            InventoryStack {
                item_id: "Item:Powder".to_string(),
                name: "Blast Powder".to_string().to_string(),
                kind: "resource".to_string(),
                rarity: "uncommon".to_string(),
                quantity: 200,
            },
            InventoryStack {
                item_id: "Item:BluGlo".to_string(),
                name: "BluGlo".to_string().to_string(),
                kind: "resource".to_string(),
                rarity: "rare".to_string(),
                quantity: 40,
            },
            InventoryStack {
                item_id: "Item:OreCopper".to_string(),
                name: "Copper Ore".to_string().to_string(),
                kind: "resource".to_string(),
                rarity: "common".to_string(),
                quantity: 500,
            },
        ],
        storage: vec![
            InventoryStack {
                item_id: "Item:OreSunbeam".to_string(),
                name: "Sunbeam Crystal".to_string().to_string(),
                kind: "resource".to_string(),
                rarity: "legendary".to_string(),
                quantity: 999,
            },
            InventoryStack {
                item_id: "Item:OreBrightcore".to_string(),
                name: "Brightcore".to_string().to_string(),
                kind: "resource".to_string(),
                rarity: "legendary".to_string(),
                quantity: 999,
            },
        ],
        storm_shield: vec![
            StormShieldProgress {
                zone: "Stonewood".to_string(),
                playlists: vec!["Playlist_Campaign_Stonewood".to_string()],
                defense_level: 10,
                max_defense: 10,
                unlocked: true,
                completed: true,
            },
            StormShieldProgress {
                zone: "Plankerton".to_string(),
                playlists: vec!["Playlist_Campaign_Plankerton".to_string()],
                defense_level: 10,
                max_defense: 10,
                unlocked: true,
                completed: true,
            },
            StormShieldProgress {
                zone: "CannyValley".to_string(),
                playlists: vec!["Playlist_Campaign_CannyValley".to_string()],
                defense_level: 6,
                max_defense: 10,
                unlocked: true,
                completed: false,
            },
            StormShieldProgress {
                zone: "TwinePeaks".to_string(),
                playlists: vec!["Playlist_Campaign_TwinePeaks".to_string()],
                defense_level: 0,
                max_defense: 10,
                unlocked: true,
                completed: false,
            },
        ],
        ventures: VenturesProgress {
            season: "current".to_string(),
            level: 1,
            xp: 0,
            superchargers: Vec::new(),
            claimed_levels: Vec::new(),
            unlocked_zones: vec!["Stonewood".into(), "Plankerton".into()],
        },
        expeditions: vec![
            ExpeditionState {
                id: "Expedition_People_Wooden".to_string(),
                name: "Wooden Supply Cache".to_string(),
                duration_hours: 1,
                heroes_assigned: Vec::new(),
                ready_at: None,
                completed: false,
            },
            ExpeditionState {
                id: "Expedition_People_Stone".to_string(),
                name: "Stone Supply Cache".to_string(),
                duration_hours: 4,
                heroes_assigned: Vec::new(),
                ready_at: None,
                completed: false,
            },
            ExpeditionState {
                id: "Expedition_People_Metal".to_string(),
                name: "Metal Supply Cache".to_string(),
                duration_hours: 8,
                heroes_assigned: Vec::new(),
                ready_at: None,
                completed: false,
            },
            ExpeditionState {
                id: "Expedition_People_Crafting".to_string(),
                name: "Crafting Supply Cache".to_string(),
                duration_hours: 12,
                heroes_assigned: Vec::new(),
                ready_at: None,
                completed: false,
            },
        ],
        mission_history: Vec::new(),
        hero_loadouts: vec![HeroLoadout {
            id: "loadout_1".to_string(),
            name: "Main Loadout".to_string(),
            hero_id: "Hero_Outlander_EnforcerGrizzly".to_string(),
            support_ids: vec![
                "Hero_Soldier_SergeantWinter".to_string(),
                "Hero_Ninja_DragonScorch".to_string(),
                "Hero_Constructor_PowerBASEKnox".to_string(),
                "Hero_Soldier_Centurion".to_string(),
                "Hero_Outlander_FragmentFlurryJess".to_string(),
            ],
            gadget_ids: vec![
                "Gadget_HoverTurret".to_string(),
                "Gadget_HealingPad".to_string(),
            ],
            active: true,
        }],
        active_hero_loadout_id: "loadout_1".to_string(),
        vbucks_alerts: vec![
            StwVbucksAlert {
                id: "alert_stonewood_vbucks".to_string(),
                zone: "Stonewood".to_string(),
                mission_type: "Any".to_string(),
                vbucks: 50,
                claimed: false,
                cycle: 0,
            },
            StwVbucksAlert {
                id: "alert_plankerton_vbucks".to_string(),
                zone: "Plankerton".to_string(),
                mission_type: "Any".to_string(),
                vbucks: 75,
                claimed: false,
                cycle: 0,
            },
            StwVbucksAlert {
                id: "alert_twine_vbucks".to_string(),
                zone: "TwinePeaks".to_string(),
                mission_type: "Any".to_string(),
                vbucks: 100,
                claimed: false,
                cycle: 0,
            },
        ],
        daily_quests: vec![
            StwDailyQuest {
                id: "stw_daily_any_mission".to_string(),
                name: "Complete 3 Save the World missions".to_string(),
                target: 3,
                progress: 0,
                vbucks_reward: 100,
                xp_reward: 10_000,
                claimed: false,
                cycle: 0,
            },
            StwDailyQuest {
                id: "stw_daily_storm_shield".to_string(),
                name: "Complete a Storm Shield Defense".to_string(),
                target: 1,
                progress: 0,
                vbucks_reward: 150,
                xp_reward: 15_000,
                claimed: false,
                cycle: 0,
            },
            StwDailyQuest {
                id: "stw_daily_venture_dungeon".to_string(),
                name: "Complete a Ventures, Dungeon or Storm King mission".to_string(),
                target: 1,
                progress: 0,
                vbucks_reward: 75,
                xp_reward: 12_000,
                claimed: false,
                cycle: 0,
            },
        ],
        daily_cycle_day: Utc::now().format("%Y-%m-%d").to_string(),
    };
    profile.ensure_defaults();
    profile.recompute_power_level();
    profile
}

pub fn load_campaign(state: &AppState, account_id: &str) -> CampaignProfile {
    if let Ok(Some(raw)) = state.registry.kv_get(KvTable::Campaign, account_id) {
        if let Ok(mut profile) = serde_json::from_str::<CampaignProfile>(&raw) {
            profile.ensure_defaults();
            return profile;
        }
    }
    let profile = default_campaign_profile(account_id);
    let _ = save_campaign(state, &profile);
    profile
}

pub fn save_campaign(state: &AppState, profile: &CampaignProfile) -> Result<(), String> {
    let raw = serde_json::to_string(profile)
        .map_err(|e| format!("Failed to serialize campaign profile: {e}"))?;
    state
        .registry
        .kv_put(KvTable::Campaign, &profile.account_id, &raw)
}

fn campaign_response(profile: &CampaignProfile) -> Value {
    json!({
        "profile": profile,
        "heroLoadouts": profile.hero_loadouts,
        "activeHeroLoadoutId": profile.active_hero_loadout_id,
        "survivors": profile.survivors,
        "schematics": profile.schematics,
        "stormShield": profile.storm_shield,
        "storage": profile.storage,
        "vbucksAlerts": profile.vbucks_alerts,
        "dailyQuests": profile.daily_quests,
        "endgameModes": stw_endgame_modes(),
        "venturesLevel": ventures_level_from_xp(profile.ventures.xp),
        "fortStats": {
            "powerLevel": profile.power_level,
            "researchLevel": profile.research_level,
        }
    })
}

fn campaign_response_with_state(state: &AppState, profile: &CampaignProfile) -> Value {
    let mut body = campaign_response(profile);
    if let Ok(progression) = load_stw_progression(state.store.db(), &profile.account_id) {
        body["progression"] = json!(progression);
        body["founder"] = json!(progression.founder);
        body["founderTier"] = json!(progression.founder_tier);
        body["starterPack"] = json!(progression.starter_pack);
    }
    body
}

/// `GET /api/projectr/stw/campaign/:account_id`
pub async fn get_campaign(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let profile = load_campaign(&state, &account_id);
    (
        StatusCode::OK,
        Json(campaign_response_with_state(&state, &profile)),
    )
}

/// `PUT /api/projectr/stw/campaign/:account_id` — replace the whole profile.
pub async fn put_campaign(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(mut profile): Json<CampaignProfile>,
) -> impl IntoResponse {
    profile.account_id = account_id;
    profile.ensure_defaults();
    profile.recompute_power_level();
    profile.updated_at = Utc::now().to_rfc3339();
    match save_campaign(&state, &profile) {
        Ok(()) => (
            StatusCode::OK,
            Json(campaign_response_with_state(&state, &profile)),
        ),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterUpdate {
    pub heroes: Option<Vec<HeroEntry>>,
    pub survivors: Option<Vec<SurvivorEntry>>,
    pub defenders: Option<Vec<DefenderEntry>>,
    pub schematics: Option<Vec<SchematicEntry>>,
    pub research_level: Option<u32>,
    pub research_points: Option<u64>,
}

/// `POST /api/projectr/stw/campaign/:account_id/roster` — update roster slices.
pub async fn post_roster(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(update): Json<RosterUpdate>,
) -> impl IntoResponse {
    let mut profile = load_campaign(&state, &account_id);
    if let Some(v) = update.heroes {
        profile.heroes = v;
    }
    if let Some(v) = update.survivors {
        profile.survivors = v;
    }
    if let Some(v) = update.defenders {
        profile.defenders = v;
    }
    if let Some(v) = update.schematics {
        profile.schematics = v;
    }
    if let Some(v) = update.research_level {
        profile.research_level = v.min(120);
    }
    if let Some(v) = update.research_points {
        profile.research_points = v;
    }
    profile.recompute_power_level();
    profile.updated_at = Utc::now().to_rfc3339();
    match save_campaign(&state, &profile) {
        Ok(()) => (StatusCode::OK, Json(campaign_response(&profile))),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionCompleteRequest {
    #[serde(default)]
    pub zone: String,
    #[serde(default)]
    pub mission_type: String,
    #[serde(default)]
    pub power_level: Option<u32>,
    #[serde(default = "default_true")]
    pub victory: bool,
}

fn default_true() -> bool {
    true
}

/// `POST /api/projectr/stw/campaign/:account_id/mission` — complete a mission.
pub async fn post_mission_complete(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<MissionCompleteRequest>,
) -> impl IntoResponse {
    if req.zone.trim().is_empty() && req.mission_type.trim().is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Provide a zone and missionType (for example zone=TwinePeaks, missionType=RideTheLightning).",
        );
    }
    let mut profile = load_campaign(&state, &account_id);
    let power = req.power_level.unwrap_or(profile.power_level);
    let rewards =
        profile.apply_mission(req.zone.trim(), req.mission_type.trim(), power, req.victory);
    profile.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_campaign(&state, &profile) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    // STW V-Bucks alerts credit the same common_core V-Bucks balance as BR.
    let vbucks_reward = rewards
        .get("vbucksReward")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut new_balance: Option<i64> = None;
    if vbucks_reward > 0 {
        match grant_stw_rewards(
            &state.store,
            &account_id,
            vbucks_reward,
            0,
            &[],
            "stw_vbucks_alert",
        ) {
            Ok(balance) => new_balance = Some(balance),
            Err(e) => {
                return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
        }
    }
    let _ = state.store.mutate_account(&account_id, |vault| {
        vault.stw_power_level = profile.power_level;
        if profile
            .storm_shield
            .iter()
            .any(|s| s.zone.eq_ignore_ascii_case("TwinePeaks") && (s.unlocked || s.completed))
        {
            vault.stw_twine_peaks_unlocked = true;
        }
        Ok(())
    });
    (
        StatusCode::OK,
        Json(json!({
            "accountId": account_id,
            "rewards": rewards,
            "vbucksAwarded": vbucks_reward,
            "newVbucksBalance": new_balance,
            "profile": campaign_response_with_state(&state, &profile),
        })),
    )
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CraftRequest {
    pub schematic_id: String,
}

/// `POST /api/projectr/stw/campaign/:account_id/craft`
pub async fn post_craft(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<CraftRequest>,
) -> impl IntoResponse {
    if req.schematic_id.trim().is_empty() {
        return api_error(StatusCode::BAD_REQUEST, "Provide a schematicId to craft.");
    }
    let mut profile = load_campaign(&state, &account_id);
    match profile.craft_schematic(req.schematic_id.trim()) {
        Ok(crafted) => {
            profile.updated_at = Utc::now().to_rfc3339();
            if let Err(e) = save_campaign(&state, &profile) {
                return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            (
                StatusCode::OK,
                Json(json!({
                    "accountId": account_id,
                    "crafted": crafted,
                    "backpack": profile.backpack,
                })),
            )
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VentureClaimRequest {
    pub level: u32,
}

/// `POST /api/projectr/stw/campaign/:account_id/ventures/claim`
pub async fn post_venture_claim(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<VentureClaimRequest>,
) -> impl IntoResponse {
    let mut profile = load_campaign(&state, &account_id);
    match profile.claim_venture_level(req.level) {
        Ok(reward) => {
            profile.updated_at = Utc::now().to_rfc3339();
            if let Err(e) = save_campaign(&state, &profile) {
                return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            (
                StatusCode::OK,
                Json(json!({
                    "accountId": account_id,
                    "reward": reward,
                    "ventures": profile.ventures,
                })),
            )
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpeditionRequest {
    pub expedition_id: String,
    #[serde(default)]
    pub heroes: Vec<String>,
    #[serde(default)]
    pub duration_hours: Option<u32>,
}

/// `POST /api/projectr/stw/campaign/:account_id/expedition` — launch or collect.
pub async fn post_expedition(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(req): Json<ExpeditionRequest>,
) -> impl IntoResponse {
    let mut profile = load_campaign(&state, &account_id);
    let Some(exp) = profile
        .expeditions
        .iter_mut()
        .find(|e| e.id.eq_ignore_ascii_case(&req.expedition_id))
    else {
        return api_error(StatusCode::NOT_FOUND, "Expedition not found.");
    };
    if req.heroes.is_empty() && exp.ready_at.is_some() && !exp.completed {
        // Collect: grant materials to backpack.
        exp.completed = true;
        exp.ready_at = None;
        add_stack(
            &mut profile.backpack,
            "Item:OreSunbeam",
            "Sunbeam Crystal",
            "resource",
            "legendary",
            40,
        );
        add_stack(
            &mut profile.backpack,
            "Item:OreBrightcore",
            "Brightcore",
            "resource",
            "legendary",
            40,
        );
        add_stack(
            &mut profile.backpack,
            "Item:Powder",
            "Blast Powder",
            "resource",
            "uncommon",
            120,
        );
        let result = json!({ "collected": true, "expedition": exp.clone() });
        profile.updated_at = Utc::now().to_rfc3339();
        let _ = save_campaign(&state, &profile);
        return (
            StatusCode::OK,
            Json(json!({ "accountId": account_id, "result": result })),
        );
    }
    if req.heroes.is_empty() {
        return api_error(
            StatusCode::BAD_REQUEST,
            "Assign at least one hero to launch an expedition.",
        );
    }
    let hours = req
        .duration_hours
        .unwrap_or(exp.duration_hours)
        .clamp(1, 24);
    exp.duration_hours = hours;
    exp.heroes_assigned = req.heroes;
    exp.completed = false;
    exp.ready_at = Some((Utc::now() + chrono::Duration::hours(i64::from(hours))).to_rfc3339());
    let result = json!({ "launched": true, "expedition": exp.clone() });
    profile.updated_at = Utc::now().to_rfc3339();
    if let Err(e) = save_campaign(&state, &profile) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    (
        StatusCode::OK,
        Json(json!({ "accountId": account_id, "result": result })),
    )
}

// ---------------------------------------------------------------------------
// Founder & Starter Pack progression (persisted in `stw_progression`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StwProgression {
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub founder: bool,
    #[serde(default)]
    pub founder_tier: u32,
    #[serde(default)]
    pub starter_pack: bool,
    #[serde(default)]
    pub founder_vbucks_earned: i64,
    #[serde(default)]
    pub updated_at: String,
}

pub fn load_stw_progression(db: &DbPool, account_id: &str) -> Result<StwProgression, String> {
    db.with_read(|conn| {
        let row = conn
            .query_row(
                "SELECT founder, founder_tier, starter_pack, founder_vbucks_earned, updated_at \
                 FROM stw_progression WHERE account_id = ?1",
                params![account_id],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, i64>(3)?,
                        row.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| format!("Failed to load STW progression: {e}"))?;
        Ok(match row {
            Some((founder, founder_tier, starter_pack, founder_vbucks_earned, updated_at)) => {
                StwProgression {
                    account_id: account_id.to_string(),
                    founder: founder != 0,
                    founder_tier: founder_tier.max(0) as u32,
                    starter_pack: starter_pack != 0,
                    founder_vbucks_earned,
                    updated_at,
                }
            }
            None => StwProgression {
                account_id: account_id.to_string(),
                ..StwProgression::default()
            },
        })
    })
}

/// Alias for callers/tests that use the `get_` prefix.
#[allow(dead_code)]
pub fn get_stw_progression(db: &DbPool, account_id: &str) -> Result<StwProgression, String> {
    load_stw_progression(db, account_id)
}

pub fn save_stw_progression(db: &DbPool, progression: &StwProgression) -> Result<(), String> {
    db.with_tx(|tx| {
        tx.execute(
            "INSERT INTO stw_progression \
             (account_id, founder, founder_tier, starter_pack, founder_vbucks_earned, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6) \
             ON CONFLICT(account_id) DO UPDATE SET \
               founder = excluded.founder, \
               founder_tier = excluded.founder_tier, \
               starter_pack = excluded.starter_pack, \
               founder_vbucks_earned = excluded.founder_vbucks_earned, \
               updated_at = excluded.updated_at",
            params![
                progression.account_id,
                i64::from(progression.founder),
                i64::from(progression.founder_tier),
                i64::from(progression.starter_pack),
                progression.founder_vbucks_earned,
                progression.updated_at,
            ],
        )
        .map_err(|e| format!("Failed to save STW progression: {e}"))?;
        Ok(())
    })
}

/// Credit STW V-Bucks/XP/cosmetics into the SAME `common_core` V-Bucks
/// balance and `athena` locker used by Battle Royale.
pub fn grant_stw_rewards(
    store: &VaultStore,
    account_id: &str,
    vbucks: i64,
    xp: u64,
    template_ids: &[String],
    reason: &str,
) -> Result<i64, String> {
    let account_id = account_id.trim();
    if account_id.is_empty() {
        return Err("Invalid accountId.".to_string());
    }
    let _ = store.get_or_create_account(account_id, account_id)?;
    let now = Utc::now();
    let templates = template_ids.to_vec();
    let reason = reason.to_string();
    let vault = store.mutate_account(account_id, move |vault| {
        if vbucks != 0 {
            vault.vbucks = (vault.vbucks + vbucks).max(0);
        }
        if xp != 0 {
            vault.xp = vault.xp.saturating_add(xp);
        }
        if let Some(athena) = vault.profiles.get_mut("athena") {
            let mut changed = false;
            for tid in &templates {
                if !athena.items.contains_key(tid) {
                    athena.items.insert(
                        tid.clone(),
                        McpItem {
                            template_id: tid.clone(),
                            attributes: json!({
                                "item_seen": false,
                                "granted_via": reason,
                                "granted_at": now.to_rfc3339(),
                            }),
                            quantity: 1,
                        },
                    );
                    changed = true;
                }
            }
            if changed || !templates.is_empty() {
                athena.rvn = athena.rvn.saturating_add(1);
                athena.command_revision += 1;
                athena.updated = now;
            }
        }
        if let Some(cc) = vault.profiles.get_mut("common_core") {
            if let Some(mtx) = cc.items.get_mut("Currency:MtxPurchased") {
                mtx.quantity = vault.vbucks;
            }
            cc.rvn = cc.rvn.saturating_add(1);
            cc.command_revision += 1;
            cc.updated = now;
        }
        Ok(())
    })?;
    Ok(vault.vbucks)
}

/// Claim the one-time Starter Pack: unlocks founder-era cosmetics, 200 V-Bucks
/// and XP into the shared vault. Idempotent.
pub fn claim_starter_pack(store: &VaultStore, account_id: &str) -> Result<Value, String> {
    let db = store.db();
    let mut progression = load_stw_progression(db, account_id)?;
    if progression.starter_pack {
        return Ok(json!({
            "claimed": true,
            "alreadyClaimed": true,
            "starterPack": true,
            "vbucks": 0,
            "templates": [],
            "progression": progression,
        }));
    }
    let templates = vec![
        "AthenaPickaxe:Pickaxe_ID_StarterPack_Recruit".to_string(),
        "AthenaCharacter:CID_StarterPack_Recruit".to_string(),
        "AthenaGlider:Glider_ID_StarterPack_Recruit".to_string(),
    ];
    let vbucks = 200i64;
    let xp = 5_000u64;
    let balance = grant_stw_rewards(store, account_id, vbucks, xp, &templates, "starter_pack")?;
    progression.account_id = account_id.to_string();
    progression.starter_pack = true;
    progression.updated_at = Utc::now().to_rfc3339();
    save_stw_progression(db, &progression)?;
    Ok(json!({
        "claimed": true,
        "alreadyClaimed": false,
        "starterPack": true,
        "vbucks": vbucks,
        "xp": xp,
        "templates": templates,
        "newVbucksBalance": balance,
        "progression": progression,
    }))
}

/// Claim/upgrade Founder Pack rewards (tiers 1-5, 500 V-Bucks per tier).
/// Previously earned tiers are never paid twice.
pub fn claim_founder_rewards(
    store: &VaultStore,
    account_id: &str,
    requested_tier: Option<u32>,
) -> Result<Value, String> {
    let db = store.db();
    let mut progression = load_stw_progression(db, account_id)?;
    let tier = requested_tier
        .unwrap_or_else(|| progression.founder_tier.saturating_add(1).max(1))
        .clamp(1, 5);
    let target_total = i64::from(tier) * 500;
    let delta = (target_total - progression.founder_vbucks_earned).max(0);
    if progression.founder && tier <= progression.founder_tier && delta == 0 {
        return Ok(json!({
            "claimed": true,
            "alreadyClaimed": true,
            "founder": true,
            "founderTier": progression.founder_tier,
            "vbucks": 0,
            "progression": progression,
        }));
    }
    let mut templates = vec![format!("AthenaBanner:BannerToken_Founder_Tier{tier}")];
    if tier >= 3 {
        templates.push(format!("AthenaCharacter:CID_Founder_Pack_T{tier}"));
    }
    let balance = grant_stw_rewards(
        store,
        account_id,
        delta,
        10_000u64.saturating_mul(u64::from(tier)),
        &templates,
        "founder_pack",
    )?;
    progression.account_id = account_id.to_string();
    progression.founder = true;
    progression.founder_tier = progression.founder_tier.max(tier);
    progression.founder_vbucks_earned = progression.founder_vbucks_earned.max(target_total);
    progression.updated_at = Utc::now().to_rfc3339();
    save_stw_progression(db, &progression)?;
    Ok(json!({
        "claimed": true,
        "alreadyClaimed": false,
        "founder": true,
        "founderTier": progression.founder_tier,
        "vbucks": delta,
        "templates": templates,
        "newVbucksBalance": balance,
        "progression": progression,
    }))
}

/// Alias used by some clients/admin callers.
#[allow(dead_code)]
pub fn claim_founder_pack(
    store: &VaultStore,
    account_id: &str,
    tier: Option<u32>,
) -> Result<Value, String> {
    claim_founder_rewards(store, account_id, tier)
}

/// Apply an MCP Save-the-World operation against the persisted campaign
/// profile and shared vault. Returns `(profile, result, notification_type)`.
pub fn apply_mcp_operation(
    state: &AppState,
    account_id: &str,
    operation: &str,
    payload: &Value,
) -> Result<(CampaignProfile, Value, String), String> {
    let lower = operation.to_ascii_lowercase();
    match lower.as_str() {
        "craftworlditem" | "craftitem" | "craftandequipworlditem" | "craftweapon" => {
            let mut profile = load_campaign(state, account_id);
            let result = profile.craft_world_item(payload)?;
            profile.updated_at = Utc::now().to_rfc3339();
            save_campaign(state, &profile)?;
            Ok((profile, result, "CraftWorldItem".to_string()))
        }
        "assignherotoloadout"
        | "setheroloadout"
        | "setactiveheroloadout"
        | "assignhero"
        | "assignherotoall"
        | "assignsupporthero"
        | "assignheroes" => {
            let mut profile = load_campaign(state, account_id);
            let mut body = payload.clone();
            if lower == "setactiveheroloadout" {
                if let Some(loadout_id) = payload_str(payload, &["loadoutId", "loadout_id", "id"]) {
                    let obj = body
                        .as_object_mut()
                        .ok_or_else(|| "Invalid payload.".to_string())?;
                    obj.insert("active".to_string(), json!(true));
                    obj.entry("loadoutId".to_string())
                        .or_insert_with(|| json!(loadout_id));
                }
            }
            let result = profile.set_hero_loadout(&body)?;
            save_campaign(state, &profile)?;
            Ok((profile, result, "AssignHeroToLoadout".to_string()))
        }
        "assignsurvivor" | "assignsurvivortosquad" | "setsurvivorsquad" => {
            let mut profile = load_campaign(state, account_id);
            let result = profile.assign_survivor(payload)?;
            save_campaign(state, &profile)?;
            Ok((profile, result, "AssignSurvivor".to_string()))
        }
        "claimdailyquest" | "claimstwquest" | "claimstwmissionquest" => {
            let mut profile = load_campaign(state, account_id);
            let quest_id = payload_str(payload, &["questId", "quest_id", "id"])
                .map(str::to_string)
                .or_else(|| {
                    profile
                        .daily_quests
                        .iter()
                        .find(|q| !q.claimed && q.progress >= q.target)
                        .map(|q| q.id.clone())
                })
                .ok_or_else(|| "No completed STW daily quest is ready to claim.".to_string())?;
            let mut reward = profile.claim_daily_quest(&quest_id)?;
            let vbucks = reward.get("vbucks").and_then(Value::as_i64).unwrap_or(0);
            let xp = reward.get("xp").and_then(Value::as_u64).unwrap_or(0);
            let balance =
                grant_stw_rewards(&state.store, account_id, vbucks, xp, &[], "stw_daily_quest")?;
            if let Some(obj) = reward.as_object_mut() {
                obj.insert("newVbucksBalance".to_string(), json!(balance));
                obj.insert("dailyQuests".to_string(), json!(profile.daily_quests));
            }
            save_campaign(state, &profile)?;
            Ok((profile, reward, "ClaimSTWDailyQuest".to_string()))
        }
        "claimstarterpack" | "claimstarter" | "claimstarterpackrewards" => {
            let result = claim_starter_pack(&state.store, account_id)?;
            let profile = load_campaign(state, account_id);
            Ok((profile, result, "ClaimStarterPack".to_string()))
        }
        "claimfounderrewards" | "claimfounderpack" | "claimfounder" | "upgradefounderpack" => {
            let tier = payload
                .get("tier")
                .or_else(|| payload.get("founderTier"))
                .or_else(|| payload.get("founder_tier"))
                .and_then(Value::as_u64)
                .map(|v| v as u32);
            let result = claim_founder_rewards(&state.store, account_id, tier)?;
            let profile = load_campaign(state, account_id);
            Ok((profile, result, "ClaimFounderPack".to_string()))
        }
        "resetdailyquests" => {
            let mut profile = load_campaign(state, account_id);
            let day = payload_str(payload, &["day", "date"])
                .unwrap_or("1970-01-01")
                .to_string();
            profile.reset_daily_cycle(&day);
            save_campaign(state, &profile)?;
            let result = json!({
                "dailyQuests": profile.daily_quests,
                "vbucksAlerts": profile.vbucks_alerts,
                "dailyCycleDay": profile.daily_cycle_day,
            });
            Ok((profile, result, "ResetSTWDailyQuests".to_string()))
        }
        _ => Err(format!("Unsupported STW campaign operation: {operation}")),
    }
}

/// Build an MCP-compatible `campaign` profile blob from the persisted STW
/// campaign profile so game-server clients see loadouts/crafting/storage.
pub fn profile_to_mcp_json(state: &AppState, account_id: &str, profile: &CampaignProfile) -> Value {
    let vault = state.store.get_account(account_id).ok().flatten();
    let revision = vault
        .as_ref()
        .and_then(|v| v.profiles.get("campaign"))
        .map(|p| p.rvn)
        .unwrap_or(1);
    let mut items = serde_json::Map::new();
    for stack in &profile.backpack {
        items.insert(
            stack.item_id.clone(),
            json!({
                "templateId": stack.item_id,
                "quantity": stack.quantity,
                "attributes": { "level": 1, "rarity": stack.rarity },
            }),
        );
    }
    for storage_item in &profile.storage {
        items.insert(
            storage_item.item_id.clone(),
            json!({
                "templateId": storage_item.item_id,
                "quantity": storage_item.quantity,
                "attributes": { "level": 1, "rarity": storage_item.rarity },
            }),
        );
    }
    for schematic in &profile.schematics {
        items.insert(
            schematic.id.clone(),
            json!({
                "templateId": schematic.id,
                "quantity": 1,
                "attributes": { "level": schematic.power_level, "rarity": schematic.rarity },
            }),
        );
    }
    json!({
        "created": profile.updated_at,
        "updated": profile.updated_at,
        "rvn": revision,
        "wipeNumber": 0,
        "accountId": account_id,
        "profileId": "campaign",
        "version": "projectr_stw_campaign_v1",
        "items": items,
        "stats": {
            "attributes": {
                "accountId": account_id,
                "level": profile.power_level,
                "xp": profile.xp,
                "powerLevel": profile.power_level,
                "heroLoadouts": profile.hero_loadouts,
                "activeHeroLoadoutId": profile.active_hero_loadout_id,
                "survivors": profile.survivors,
                "schematics": profile.schematics,
                "stormShield": profile.storm_shield,
                "storage": profile.storage,
                "dailyQuests": profile.daily_quests,
                "vbucksAlerts": profile.vbucks_alerts,
                "founder": load_stw_progression(state.store.db(), account_id)
                    .map(|p| p.founder)
                    .unwrap_or(false),
                "founderTier": load_stw_progression(state.store.db(), account_id)
                    .map(|p| p.founder_tier)
                    .unwrap_or(0),
                "starterPack": load_stw_progression(state.store.db(), account_id)
                    .map(|p| p.starter_pack)
                    .unwrap_or(false),
            }
        },
        "commandRevision": revision,
    })
}

/// Apply a Save the World mission completion reported by the game server to
/// the persisted campaign profile: SSD/zone progression, daily quests, V-Bucks
/// alerts, and newly awarded schematics. Alert V-Bucks are credited into the
/// shared `common_core` balance.
pub fn apply_stw_mission_reward(
    state: &AppState,
    account_id: &str,
    mission_id: &str,
    reward_source: &str,
    schematics: &[String],
) -> Result<Value, String> {
    let mut profile = load_campaign(state, account_id);
    let id_lower = mission_id.to_ascii_lowercase();
    let source_lower = reward_source.to_ascii_lowercase();
    let (zone, mission_type): (&str, &str) = if source_lower.contains("ssd")
        || id_lower.starts_with("ssd")
        || source_lower.contains("stormshield")
    {
        let zone = if id_lower.contains("plankerton") {
            "Plankerton"
        } else if id_lower.contains("canny") {
            "CannyValley"
        } else if id_lower.contains("twine") {
            "TwinePeaks"
        } else {
            "Stonewood"
        };
        (zone, "StormShieldDefense")
    } else if id_lower.contains("mythicstormking") || source_lower.contains("msk") {
        ("TwinePeaks", "MythicStormKing")
    } else if id_lower.contains("ventures") || source_lower.contains("venture") {
        ("Ventures", "VenturesMission")
    } else if id_lower.contains("dungeon") {
        ("Dungeons", "Dungeon")
    } else if id_lower.contains("stonewood") {
        ("Stonewood", "Mission")
    } else if id_lower.contains("plankerton") {
        ("Plankerton", "Mission")
    } else if id_lower.contains("canny") {
        ("CannyValley", "Mission")
    } else if id_lower.contains("twine") {
        ("TwinePeaks", "Mission")
    } else {
        ("", "Mission")
    };
    let power = profile.power_level.max(1);
    let mut rewards = profile.apply_mission(zone, mission_type, power, true);
    let mut added_schematics: Vec<String> = Vec::new();
    for raw in schematics {
        let raw = raw.trim();
        if raw.is_empty() {
            continue;
        }
        let id = if raw.to_ascii_lowercase().starts_with("schematic") {
            raw.to_string()
        } else {
            format!("Schematic:{raw}")
        };
        if profile
            .schematics
            .iter()
            .any(|s| s.id.eq_ignore_ascii_case(&id))
        {
            continue;
        }
        let short = id.rsplit([':', '_']).next().unwrap_or(&id);
        let name = short
            .split('_')
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        let lower = raw.to_ascii_lowercase();
        let kind = if lower.contains("trap") || lower.contains("wall") || lower.contains("floor") {
            "trap"
        } else {
            "weapon"
        };
        profile.schematics.push(SchematicEntry {
            id: id.clone(),
            name: if name.is_empty() {
                "ProjectR Reward".to_string()
            } else {
                name
            },
            kind: kind.to_string(),
            rarity: "legendary".to_string(),
            level: 50,
            power_level: power.max(50),
            perks: Vec::new(),
            crafted_count: 0,
        });
        added_schematics.push(id);
    }
    profile.updated_at = Utc::now().to_rfc3339();
    save_campaign(state, &profile)?;
    let alert_vbucks = rewards
        .get("vbucksReward")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let mut balance = None;
    if alert_vbucks > 0 {
        balance = Some(grant_stw_rewards(
            &state.store,
            account_id,
            alert_vbucks,
            0,
            &added_schematics,
            "stw_vbucks_alert",
        )?);
    }
    if let Some(obj) = rewards.as_object_mut() {
        obj.insert("schematicsAdded".to_string(), json!(added_schematics));
        obj.insert("powerLevel".to_string(), json!(profile.power_level));
        if let Some(balance) = balance {
            obj.insert("newVbucksBalance".to_string(), json!(balance));
        }
    }
    Ok(rewards)
}

// ---------------------------------------------------------------------------
// HTTP routes for STW loadouts, survivors, crafting, alerts, and progression
// ---------------------------------------------------------------------------

/// `POST /api/projectr/stw/campaign/:account_id/loadout`
pub async fn post_hero_loadout(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let mut profile = load_campaign(&state, &account_id);
    match profile.set_hero_loadout(&payload) {
        Ok(result) => {
            if let Err(e) = save_campaign(&state, &profile) {
                return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            (
                StatusCode::OK,
                Json(json!({
                    "accountId": account_id,
                    "result": result,
                    "heroLoadouts": profile.hero_loadouts,
                    "activeHeroLoadoutId": profile.active_hero_loadout_id,
                    "powerLevel": profile.power_level,
                })),
            )
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

/// `POST /api/projectr/stw/campaign/:account_id/survivor`
pub async fn post_survivor(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let mut profile = load_campaign(&state, &account_id);
    match profile.assign_survivor(&payload) {
        Ok(result) => {
            if let Err(e) = save_campaign(&state, &profile) {
                return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            (
                StatusCode::OK,
                Json(json!({
                    "accountId": account_id,
                    "result": result,
                    "survivors": profile.survivors,
                    "powerLevel": profile.power_level,
                })),
            )
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

/// `POST /api/projectr/stw/campaign/:account_id/craft-world-item`
pub async fn post_craft_world_item(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let mut profile = load_campaign(&state, &account_id);
    match profile.craft_world_item(&payload) {
        Ok(result) => {
            if let Err(e) = save_campaign(&state, &profile) {
                return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
            }
            (
                StatusCode::OK,
                Json(json!({
                    "accountId": account_id,
                    "result": result,
                    "backpack": profile.backpack,
                    "schematics": profile.schematics,
                })),
            )
        }
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

/// `POST /api/projectr/stw/campaign/:account_id/daily-quest/claim`
pub async fn post_claim_daily_quest(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let mut profile = load_campaign(&state, &account_id);
    let quest_id = payload_str(&payload, &["questId", "quest_id", "id"])
        .map(str::to_string)
        .or_else(|| {
            profile
                .daily_quests
                .iter()
                .find(|q| !q.claimed && q.progress >= q.target)
                .map(|q| q.id.clone())
        });
    let Some(quest_id) = quest_id else {
        return api_error(
            StatusCode::BAD_REQUEST,
            "No completed STW daily quest is ready to claim.",
        );
    };
    let mut reward = match profile.claim_daily_quest(&quest_id) {
        Ok(reward) => reward,
        Err(e) => return api_error(StatusCode::BAD_REQUEST, e),
    };
    let vbucks = reward.get("vbucks").and_then(Value::as_i64).unwrap_or(0);
    let xp = reward.get("xp").and_then(Value::as_u64).unwrap_or(0);
    let balance = match grant_stw_rewards(
        &state.store,
        &account_id,
        vbucks,
        xp,
        &[],
        "stw_daily_quest",
    ) {
        Ok(balance) => balance,
        Err(e) => return api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    if let Some(obj) = reward.as_object_mut() {
        obj.insert("newVbucksBalance".to_string(), json!(balance));
    }
    if let Err(e) = save_campaign(&state, &profile) {
        return api_error(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    (
        StatusCode::OK,
        Json(json!({
            "accountId": account_id,
            "reward": reward,
            "dailyQuests": profile.daily_quests,
            "newVbucksBalance": balance,
        })),
    )
}

/// `GET /api/projectr/stw/progression/:account_id`
pub async fn get_progression(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match load_stw_progression(state.store.db(), &account_id) {
        Ok(progression) => (
            StatusCode::OK,
            Json(json!({ "accountId": account_id, "progression": progression })),
        ),
        Err(e) => api_error(StatusCode::INTERNAL_SERVER_ERROR, e),
    }
}

/// `POST /api/projectr/stw/starter-pack/:account_id`
pub async fn post_claim_starter_pack(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    match claim_starter_pack(&state.store, &account_id) {
        Ok(result) => (
            StatusCode::OK,
            Json(json!({ "accountId": account_id, "result": result })),
        ),
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

/// `POST /api/projectr/stw/founder/:account_id`
pub async fn post_claim_founder(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    body: Bytes,
) -> impl IntoResponse {
    let payload: Value = serde_json::from_slice(&body).unwrap_or_else(|_| json!({}));
    let tier = payload
        .get("tier")
        .or_else(|| payload.get("founderTier"))
        .or_else(|| payload.get("founder_tier"))
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    match claim_founder_rewards(&state.store, &account_id, tier) {
        Ok(result) => (
            StatusCode::OK,
            Json(json!({ "accountId": account_id, "result": result })),
        ),
        Err(e) => api_error(StatusCode::BAD_REQUEST, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_profile_has_all_zones_and_strong_power_level() {
        let p = default_campaign_profile("tester");
        assert_eq!(p.storm_shield.len(), 4);
        assert!(p.power_level >= 100, "power level was {}", p.power_level);
        assert!(p.heroes.iter().any(|h| h.ability == "Teddy"));
        assert!(p.heroes.iter().any(|h| h.ability == "BASE"));
    }

    #[test]
    fn storm_shield_mission_advances_defense_and_unlocks_next_zone() {
        let mut p = default_campaign_profile("tester");
        // Canny Valley is at 6/10; complete defenses until done, then Twine stays unlocked.
        for _ in 0..4 {
            p.apply_mission("CannyValley", "StormShieldDefense", 120, true);
        }
        let canny = p
            .storm_shield
            .iter()
            .find(|s| s.zone == "CannyValley")
            .unwrap();
        assert_eq!(canny.defense_level, 10);
        assert!(canny.completed);
        // A failed defense does not change progress.
        p.apply_mission("TwinePeaks", "StormShieldDefense", 130, false);
        let twine = p
            .storm_shield
            .iter()
            .find(|s| s.zone == "TwinePeaks")
            .unwrap();
        assert_eq!(twine.defense_level, 0);
    }

    #[test]
    fn crafting_consumes_powder_and_adds_backpack_item() {
        let mut p = default_campaign_profile("tester");
        let out = p.craft_schematic("Schematic_WID_Assault_Nocturno").unwrap();
        assert_eq!(out["name"], "Nocturno");
        let powder = p
            .backpack
            .iter()
            .find(|s| s.item_id == "Item:Powder")
            .unwrap();
        assert_eq!(powder.quantity, 190);
        assert!(p
            .backpack
            .iter()
            .any(|s| s.item_id == "Crafted:Schematic_WID_Assault_Nocturno"));
    }

    #[test]
    fn venture_levels_need_xp_before_claim() {
        let mut p = default_campaign_profile("tester");
        assert!(p.claim_venture_level(2).is_err());
        p.ventures.xp = 50_000;
        let reward = p.claim_venture_level(2).unwrap();
        assert!(reward.starts_with("Supercharger_"));
        assert!(p.claim_venture_level(2).is_err());
    }

    #[test]
    fn hero_loadouts_survivors_and_craft_world_item_work() {
        let mut p = default_campaign_profile("tester");
        let out = p
            .set_hero_loadout(&json!({
                "loadoutId": "loadout_2",
                "name": "Support",
                "heroId": "Hero_Soldier_SergeantWinter",
                "supportIds": ["Hero_Ninja_DragonScorch", "Hero_Constructor_PowerBASEKnox"],
                "gadgetIds": ["Gadget_HoverTurret"],
                "active": true
            }))
            .unwrap();
        assert_eq!(out["activeHeroLoadoutId"], "loadout_2");
        assert_eq!(p.hero_loadouts.len(), 2);
        assert!(p
            .set_hero_loadout(&json!({ "heroId": "Hero_Not_Owned" }))
            .is_err());
        let surv = p
            .assign_survivor(&json!({
                "survivorId": "Survivor_Fortitude_1",
                "squad": "Tech",
                "isLead": true
            }))
            .unwrap();
        assert_eq!(surv["survivor"]["squad"], "Tech");
        assert_eq!(surv["survivor"]["isLead"], true);
        let crafted = p
            .craft_world_item(&json!({ "schematicId": "Schematic_WID_Assault_Nocturno" }))
            .unwrap();
        assert_eq!(crafted["source"], "CraftWorldItem");
        assert!(p
            .backpack
            .iter()
            .any(|s| s.item_id == "Crafted:Schematic_WID_Assault_Nocturno"));
    }

    #[test]
    fn stw_mission_alerts_and_daily_quests_progress_and_reset() {
        let mut p = default_campaign_profile("tester");
        let rewards = p.apply_mission("Stonewood", "StormShieldDefense", 10, true);
        assert_eq!(rewards["vbucksReward"], 50);
        assert!(
            p.vbucks_alerts
                .iter()
                .find(|a| a.zone == "Stonewood")
                .unwrap()
                .claimed
        );
        assert_eq!(
            p.daily_quests
                .iter()
                .find(|q| q.id == "stw_daily_storm_shield")
                .unwrap()
                .progress,
            1
        );
        assert_eq!(
            p.daily_quests
                .iter()
                .find(|q| q.id == "stw_daily_any_mission")
                .unwrap()
                .progress,
            1
        );
        let claim = p.claim_daily_quest("stw_daily_storm_shield").unwrap();
        assert_eq!(claim["vbucks"], 150);
        assert!(p.claim_daily_quest("stw_daily_storm_shield").is_err());
        let _ = p.apply_mission("Ventures", "RideTheLightning", 70, true);
        assert_eq!(
            p.daily_quests
                .iter()
                .find(|q| q.id == "stw_daily_venture_dungeon")
                .unwrap()
                .progress,
            1
        );
        assert!(p.reset_daily_cycle("2999-01-01"));
        assert!(
            !p.vbucks_alerts
                .iter()
                .find(|a| a.zone == "Stonewood")
                .unwrap()
                .claimed
        );
        assert_eq!(
            p.daily_quests
                .iter()
                .find(|q| q.id == "stw_daily_storm_shield")
                .unwrap()
                .progress,
            0
        );
    }

    #[test]
    fn starter_and_founder_progression_credit_shared_vault_once() {
        let dir = std::env::temp_dir().join(format!(
            "projectr_stw_prog_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut config = project_r_shared::ProjectRConfig::default();
        config.storage.database_dir = dir.to_string_lossy().to_string();
        config.storage.database_file = String::new();
        let store = VaultStore::open(&config).expect("open store");
        let account = "StwProgressTester";
        let baseline = store
            .get_or_create_account(account, account)
            .unwrap()
            .vbucks;
        let first = claim_starter_pack(&store, account).unwrap();
        assert_eq!(first["alreadyClaimed"], false);
        assert_eq!(first["vbucks"], 200);
        let second = claim_starter_pack(&store, account).unwrap();
        assert_eq!(second["alreadyClaimed"], true);
        assert_eq!(second["vbucks"], 0);
        let f1 = claim_founder_rewards(&store, account, None).unwrap();
        assert_eq!(f1["founderTier"], 1);
        assert_eq!(f1["vbucks"], 500);
        let f2 = claim_founder_rewards(&store, account, None).unwrap();
        assert_eq!(f2["founderTier"], 2);
        assert_eq!(f2["vbucks"], 500);
        let again = claim_founder_rewards(&store, account, Some(1)).unwrap();
        assert_eq!(again["alreadyClaimed"], true);
        assert_eq!(again["vbucks"], 0);
        let vault = store.get_account(account).unwrap().unwrap();
        assert_eq!(vault.vbucks, baseline + 1200);
        let prog = load_stw_progression(store.db(), account).unwrap();
        assert!(prog.starter_pack && prog.founder);
        assert_eq!(prog.founder_tier, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
