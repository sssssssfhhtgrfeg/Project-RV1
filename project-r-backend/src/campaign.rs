//! Save the World campaign profile backed by redb.
//!
//! Stores Heroes, Survivors (with personality and set bonuses), Defenders,
//! Schematics, Research, Storm Shield progress, Ventures, Expeditions, and
//! Backpack / Storage inventories. Power Level is recomputed from the roster.

use crate::registry::KvTable;
use crate::{api_error, AppState};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use chrono::Utc;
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

impl CampaignProfile {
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
        let mut notes: Vec<String> = Vec::new();
        let zone_key = zone.to_ascii_lowercase();
        let kind_key = mission_type.to_ascii_lowercase();

        if victory {
            xp_gain = 25_000 + u64::from(power_level.min(160)) * 600;
            gold_gain = 60 + power_level;
            let is_defense = kind_key.contains("stormshield")
                || kind_key.contains("storm_shield")
                || kind_key.contains("defense")
                || kind_key.contains("defence");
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
        } else {
            notes.push("Mission failed. No rewards granted; progress kept.".to_string());
        }

        let rewards = json!({
            "victory": victory,
            "xp": xp_gain,
            "goldBars": gold_gain,
            "notes": notes,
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
    };
    profile.recompute_power_level();
    profile
}

pub fn load_campaign(state: &AppState, account_id: &str) -> CampaignProfile {
    if let Ok(Some(raw)) = state.registry.kv_get(KvTable::Campaign, account_id) {
        if let Ok(profile) = serde_json::from_str::<CampaignProfile>(&raw) {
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
        "endgameModes": stw_endgame_modes(),
        "venturesLevel": ventures_level_from_xp(profile.ventures.xp),
        "fortStats": {
            "powerLevel": profile.power_level,
            "researchLevel": profile.research_level,
        }
    })
}

/// `GET /api/projectr/stw/campaign/:account_id`
pub async fn get_campaign(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> impl IntoResponse {
    let profile = load_campaign(&state, &account_id);
    (StatusCode::OK, Json(campaign_response(&profile)))
}

/// `PUT /api/projectr/stw/campaign/:account_id` — replace the whole profile.
pub async fn put_campaign(
    Path(account_id): Path<String>,
    State(state): State<Arc<AppState>>,
    Json(mut profile): Json<CampaignProfile>,
) -> impl IntoResponse {
    profile.account_id = account_id;
    profile.recompute_power_level();
    profile.updated_at = Utc::now().to_rfc3339();
    match save_campaign(&state, &profile) {
        Ok(()) => (StatusCode::OK, Json(campaign_response(&profile))),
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
    (
        StatusCode::OK,
        Json(json!({
            "accountId": account_id,
            "rewards": rewards,
            "profile": campaign_response(&profile),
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
}
