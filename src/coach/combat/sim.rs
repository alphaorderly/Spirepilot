use super::super::decision::{items, key, legal, name, number, s, tr};
use super::briefing::format_step_label;
use super::types::{CombatOutcome, CombatPlan, CombatStep};
use super::{MAX_NODES, MAX_SIM_CARDS, MAX_SIM_STEPS};
use serde_json::{json, Value};
use std::collections::HashMap;

/// How one play's damage against one enemy is built, mirroring the game's damage hook order.
#[derive(Clone, Debug, PartialEq)]
struct HitModel {
    /// Per-hit damage in the current state (the game's own full calculation).
    now: i64,
    /// Base damage after additive hooks (Strength, enchantments); None when the bridge sent no breakdown.
    additive: Option<f64>,
    /// Product of multiplicative hooks (Vulnerable, Weak, ...) in the current state.
    multiplier: f64,
    /// Damage cap hooks (Intangible).
    cap: Option<i64>,
}

/// Power changes a play makes after it deals its damage, as read from the card's OnPlay code.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Effect {
    EnemyVulnerable,
    EnemyWeak,
    /// Strength change on enemies (negative: Disarm-style debuffs lower their attacks this turn).
    EnemyStrength(i64),
    EnemyPoison(i64),
    EnemyDoom(i64),
    SelfStrength(i64),
    SelfDexterity(i64),
    /// Vigor: bonus damage on the next powered attack card, consumed by it.
    SelfVigor(i64),
    SelfWeak,
    SelfVulnerable,
    SelfFrail,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum ApplyTo {
    Target,
    AllEnemies,
    Player,
}

#[derive(Clone, Debug)]
pub(super) struct SimCard {
    pub(super) key: String,
    label_base: String,
    cost: i64,
    star_cost: i64,
    hits: i64,
    play_count: i64,
    pub(super) block: i64,
    has_block: bool,
    aoe: bool,
    targeted: bool,
    potion: bool,
    skill: bool,
    /// Powered attack: Strength, Vulnerable and Weak apply (cards yes, potions no).
    powered: bool,
    /// Osty attack (Necrobinder): dealt by Osty, so player Strength/Vigor/Pen Nib do not apply.
    osty_attack: bool,
    valid_targets: Vec<usize>,
    /// One entry per enemy index; empty when the play deals no damage.
    hit_models: Vec<HitModel>,
    /// Untargeted total damage + block, used only to order candidates.
    rank: i64,
    effects: Vec<(Effect, ApplyTo)>,
    energy_gain: i64,
    star_gain: i64,
    /// HP the player pays to play it (Hemokinesis-style), lost before the damage resolves.
    self_hp_loss: i64,
    /// X-cost attack whose hit count is the energy spent (plus Chemical X-style bonus); spends all energy.
    x_hits: bool,
    x_bonus: i64,
    /// Creature the play must be aimed at when it is not an enemy (the player's own key for AnyPlayer potions).
    fixed_target: Option<String>,
}

impl SimCard {
    pub(super) fn deals_damage(&self) -> bool {
        self.hit_models.iter().any(|m| m.now > 0 || m.additive.is_some())
    }

    /// Two plays are interchangeable when every simulated property matches (identical copies in hand).
    pub(super) fn same_play(&self, other: &Self) -> bool {
        self.cost == other.cost
            && self.star_cost == other.star_cost
            && self.hits == other.hits
            && self.play_count == other.play_count
            && self.block == other.block
            && self.has_block == other.has_block
            && self.aoe == other.aoe
            && self.targeted == other.targeted
            && self.potion == other.potion
            && self.skill == other.skill
            && self.powered == other.powered
            && self.osty_attack == other.osty_attack
            && self.valid_targets == other.valid_targets
            && self.hit_models == other.hit_models
            && self.effects == other.effects
            && self.star_gain == other.star_gain
            && self.energy_gain == other.energy_gain
            && self.self_hp_loss == other.self_hp_loss
            && self.x_hits == other.x_hits
            && self.x_bonus == other.x_bonus
    }
}

#[derive(Clone, Debug)]
pub(super) struct SimEnemy {
    id: String,
    name: String,
    pub(super) hp: i64,
    max_hp: i64,
    pub(super) block: i64,
    /// Per-hit damage and hit count for each attacking intent in the enemy's move.
    attack_intents: Vec<(i64, i64)>,
    vulnerable: bool,
    weak: bool,
    vulnerable_mult: f64,
    weak_mult: f64,
    hittable: bool,
    secondary: bool,
    initial_artifact: i64,
    initial_poison: i64,
    initial_doom: i64,
    guard: EnemyGuard,
}

impl SimEnemy {
    pub(super) fn total_intent_damage(&self) -> i64 {
        self.attack_intents.iter().map(|&(d, h)| d.max(0) * h.max(0)).sum()
    }
}

/// How an enemy's powers change what the simulator may promise about killing it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct EnemyGuard {
    /// A power the simulator cannot model (revive, split, damage caps): never promise a kill.
    untrusted: bool,
    /// Every attack hit deals at most 1 damage (fallback when the bridge sent no damage cap).
    intangible: bool,
    /// Damage dealt back per attack hit (Thorns before the hit, Flame Barrier after); hits the player's block first.
    reflect: i64,
    /// Most HP this enemy can lose per hit (Hard to Kill).
    hp_loss_cap: Option<i64>,
    /// Slippery stacks: caps the next N hits to 1 HP loss each, decrementing on damage.
    slippery_stacks: i64,
    /// Hardened Shell: cumulative HP loss cap for this entire turn.
    hardened_shell: Option<i64>,
    /// Strength this enemy gains whenever the player plays a Skill (Enrage).
    enrage: i64,
    /// Block gained after the first attack card that damages it (Curl Up).
    curl_up: i64,
    /// Block gained after the first attack card that deals it unblocked damage (Skittish).
    skittish: i64,
    /// Blocked damage from powered attacks is dealt back to the attacker (Reflect).
    reflect_blocked: bool,
    /// Damage dealt to the player when it dies (Explosive).
    explosive: i64,
    /// Regen heals before Doom checks at end of enemy turn.
    regen: i64,
}

/// Everything fixed during one turn simulation.
pub(super) struct Sim {
    player_known: bool,
    pub(super) hp: i64,
    pub(super) enemies: Vec<SimEnemy>,
    pub(super) cards: Vec<SimCard>,
    self_weak: bool,
    self_vulnerable: bool,
    self_frail: bool,
    no_block: bool,
    no_energy_gain: bool,
    constrict: i64,
    pay_energy_with_stars: bool,
    pen_nib_active: bool,
    /// Vigor the player already has; it is part of every attack's current damage until consumed.
    vigor: i64,
    /// Names of playable cards left out of the simulation (draws, randomness, unmodeled effects, over the cap).
    pub(super) excluded: Vec<String>,
    /// Buffer stacks: each one cancels the next instance of HP loss.
    buffer: i64,
    /// Block that arrives at end of turn before enemies act (Plating, Frost orbs).
    end_turn_block: i64,
    /// Orichalcum block gained at end of turn only when player has 0 block.
    orichalcum_block: i64,
    /// Osty HP+Block absorbing unblocked damage for Necrobinder (DieForYou).
    osty_soak: i64,
    /// Osty HP+Block redirecting pre-block powered attacks for Necrobinder (WuppysLoyalty).
    osty_pre_block_soak: i64,
    /// Tungsten Rod HP loss reduction per unblocked hit after Osty.
    tungsten_rod: i64,
    /// Beating Remnant remaining HP loss cap this turn.
    beating_remnant_left: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct EnemyBoard {
    pub(super) hp: i64,
    pub(super) block: i64,
    vulnerable: bool,
    weak: bool,
    artifact: i64,
    pub(super) poison: i64,
    pub(super) doom: i64,
    slippery_left: i64,
    hardened_shell_left: Option<i64>,
    /// Strength gained (Enrage) or lost (debuffs) this turn.
    strength_delta: i64,
    curl_up_ready: bool,
    skittish_ready: bool,
}

impl EnemyBoard {
    /// Dies immediately or to Poison at the start of the enemy turn before attacking.
    pub(super) fn dies_before_attacking(&self) -> bool {
        self.hp <= 0 || self.poison >= self.hp
    }
    /// Dies this round (direct kill, Poison at enemy turn start, or Doom after Regen at enemy turn end).
    pub(super) fn dies_this_round(&self, enemy: &SimEnemy) -> bool {
        if self.dies_before_attacking() {
            return true;
        }
        let hp_before_doom = (self.hp - self.poison + enemy.guard.regen).min(enemy.max_hp);
        self.doom >= hp_before_doom
    }
}

/// Mutable turn state; equal boards are merged so different orders reaching the same state are searched once.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) struct Board {
    used: u32,
    pub(super) energy: i64,
    pub(super) stars: i64,
    pub(super) block: i64,
    pub(super) hp_lost: i64,
    strength: i64,
    dexterity: i64,
    vigor: i64,
    pen_nib_used: bool,
    weak: bool,
    vulnerable: bool,
    frail: bool,
    potions: usize,
    pub(super) enemies: Vec<EnemyBoard>,
}

const SELF_WEAK_MULT: f64 = 0.75;
const SELF_VULNERABLE_MULT: f64 = 1.5;
const FRAIL_MULT: f64 = 0.75;

impl Sim {
    pub(super) fn start(&self, energy: i64, stars: i64, block: i64) -> Board {
        Board {
            used: 0,
            energy,
            stars,
            block,
            hp_lost: 0,
            strength: 0,
            dexterity: 0,
            vigor: self.vigor,
            pen_nib_used: false,
            weak: self.self_weak,
            vulnerable: self.self_vulnerable,
            frail: self.self_frail,
            potions: 0,
            enemies: self
                .enemies
                .iter()
                .map(|e| EnemyBoard {
                    hp: e.hp,
                    block: e.block,
                    vulnerable: e.vulnerable,
                    weak: e.weak,
                    artifact: e.initial_artifact,
                    poison: e.initial_poison,
                    doom: e.initial_doom,
                    slippery_left: e.guard.slippery_stacks,
                    hardened_shell_left: e.guard.hardened_shell,
                    strength_delta: 0,
                    curl_up_ready: e.guard.curl_up > 0,
                    skittish_ready: e.guard.skittish > 0,
                })
                .collect(),
        }
    }

    /// Per-hit damage of a play against one enemy on this board: the game's current value, adjusted only
    /// for what changed this turn (Strength gained, Vulnerable/Weak newly applied, Vigor/Pen Nib consumed).
    pub(super) fn hit_damage(&self, board: &Board, card: &SimCard, idx: usize) -> i64 {
        let model = &card.hit_models[idx];
        let enemy = &self.enemies[idx];
        let mut extra = 1.0;
        let mut strength = 0;
        if card.powered {
            if board.enemies[idx].vulnerable && !enemy.vulnerable {
                extra *= enemy.vulnerable_mult;
            }
            if !card.potion && self.pen_nib_active && board.pen_nib_used {
                extra *= 0.5;
            }
            if !card.osty_attack {
                if board.weak && !self.self_weak {
                    extra *= SELF_WEAK_MULT;
                }
                // Vigor gained this turn adds; Vigor already counted in the game's value drops once consumed.
                strength = board.strength + board.vigor - self.vigor;
            }
        }
        let mut dmg = if strength == 0 && extra == 1.0 {
            model.now
        } else {
            match model.additive {
                Some(additive) => {
                    ((additive + strength as f64).max(0.0) * model.multiplier * extra + 1e-6).floor() as i64
                }
                None => (((model.now + strength).max(0)) as f64 * extra + 1e-6).floor() as i64,
            }
        };
        if let Some(cap) = model.cap {
            dmg = dmg.min(cap);
        }
        if enemy.guard.intangible {
            dmg = dmg.min(1);
        }
        dmg.max(0)
    }

    pub(super) fn primary_all_directly_dead(&self, board: &Board) -> bool {
        let has_primary = self.enemies.iter().any(|e| !e.secondary);
        !self.enemies.is_empty()
            && self
                .enemies
                .iter()
                .zip(&board.enemies)
                .filter(|(e, _)| !has_primary || !e.secondary)
                .all(|(_, b)| b.hp <= 0)
    }

    pub(super) fn primary_all_dead_before_attack(&self, board: &Board) -> bool {
        let has_primary = self.enemies.iter().any(|e| !e.secondary);
        !self.enemies.is_empty()
            && self
                .enemies
                .iter()
                .zip(&board.enemies)
                .filter(|(e, _)| !has_primary || !e.secondary)
                .all(|(_, b)| b.dies_before_attacking())
    }

    /// Damage the player still takes at end of turn on this board, plus HP already lost this turn.
    /// Order matches STS2 hooks: Orichalcum/end-of-turn block -> Constrict (player turn end) ->
    /// Osty WuppysLoyalty (pre-block) -> Block -> Buffer -> Osty DieForYou -> TungstenRod -> BeatingRemnant.
    pub(super) fn taken(&self, board: &Board) -> i64 {
        let orichalcum = if board.block == 0 { self.orichalcum_block } else { 0 };
        let mut block = board.block + orichalcum + self.end_turn_block;
        let mut buffer = self.buffer;
        let mut osty_pre = self.osty_pre_block_soak;
        let mut osty = self.osty_soak;
        let mut lost = 0;

        // Constrict deals unpowered damage at player AfterSideTurnEnd (before enemy turn Poison/Doom).
        if self.constrict > 0 && !self.primary_all_directly_dead(board) {
            let absorbed = block.min(self.constrict);
            block -= absorbed;
            let unblocked = self.constrict - absorbed;
            if unblocked > 0 {
                if buffer > 0 {
                    buffer -= 1;
                } else {
                    lost += (unblocked - self.tungsten_rod).max(0);
                }
            }
        }

        for (per, hits) in self.incoming_hits(board) {
            for _ in 0..hits.min(64) {
                if osty_pre > 0 {
                    // WuppysLoyalty redirects the entire powered attack hit to Osty before player Block.
                    osty_pre = (osty_pre - per).max(0);
                    osty = osty.min(osty_pre);
                    continue;
                }
                let absorbed = block.min(per);
                block -= absorbed;
                let unblocked = per - absorbed;
                if unblocked > 0 {
                    if buffer > 0 {
                        buffer -= 1;
                    } else {
                        let soaked = osty.min(unblocked);
                        osty -= soaked;
                        let mut dmg = unblocked - soaked;
                        if dmg > 0 {
                            dmg = (dmg - self.tungsten_rod).max(0);
                        }
                        lost += dmg;
                    }
                }
            }
        }
        let mut total_lost = lost + board.hp_lost;
        if let Some(cap) = self.beating_remnant_left {
            total_lost = total_lost.min(cap);
        }
        total_lost
    }

    /// Per-hit damage and hit count of every living attacker on this board that survives Poison until its attack.
    pub(super) fn incoming_hits(&self, board: &Board) -> Vec<(i64, i64)> {
        if self.primary_all_dead_before_attack(board) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (e, b) in self.enemies.iter().zip(&board.enemies) {
            if b.dies_before_attacking() || e.attack_intents.is_empty() {
                continue;
            }
            // Strength gained this turn passes through the multipliers already in the intent (Weak, Vulnerable).
            let mut existing = 1.0;
            if e.weak {
                existing *= e.weak_mult;
            }
            if self.self_vulnerable {
                existing *= SELF_VULNERABLE_MULT;
            }
            for &(intent_hit, hits) in &e.attack_intents {
                if hits <= 0 {
                    continue;
                }
                let mut per = (intent_hit as f64 + b.strength_delta as f64 * existing).max(0.0);
                if b.weak && !e.weak {
                    per *= e.weak_mult;
                }
                if board.vulnerable && !self.self_vulnerable {
                    per *= SELF_VULNERABLE_MULT;
                }
                let per_i64 = (per + 1e-6).floor() as i64;
                if per_i64 > 0 {
                    out.push((per_i64, hits));
                }
            }
        }
        out
    }

    /// Play one card or potion; None when it is unaffordable or the player dies mid-play.
    pub(super) fn play(&self, board: &Board, ci: usize, target: Option<usize>) -> Option<Board> {
        let card = &self.cards[ci];
        // An X-cost attack spends all remaining energy and hits once per energy spent.
        let (energy_spend, star_spend, hits) = if card.x_hits {
            (board.energy, card.star_cost, board.energy + card.x_bonus)
        } else {
            let excess = (card.cost - board.energy).max(0);
            if excess > 0 && !self.pay_energy_with_stars {
                return None;
            }
            (card.cost.min(board.energy), card.star_cost + excess, card.hits)
        };
        if energy_spend > board.energy || star_spend > board.stars || hits <= 0 {
            return None;
        }
        let mut next = board.clone();
        next.used |= 1u32 << ci;
        next.energy -= energy_spend;
        next.stars -= star_spend;
        next.potions += usize::from(card.potion);

        let apply_hp_loss = |next: &mut Board, raw: i64| -> bool {
            let mut loss = (raw - self.tungsten_rod).max(0);
            if let Some(cap) = self.beating_remnant_left {
                let remaining_cap = (cap - next.hp_lost).max(0);
                loss = loss.min(remaining_cap);
            }
            next.hp_lost += loss;
            next.hp_lost < self.hp
        };

        for _ in 0..card.play_count.clamp(1, 32) {
            if card.self_hp_loss > 0 && !apply_hp_loss(&mut next, card.self_hp_loss) {
                return None;
            }

            // Block resolves with the card's current preview plus Dexterity gained this turn (scaled by Frail).
            if card.has_block && (card.potion || !self.no_block) {
                let block = if card.potion {
                    card.block
                } else if self.self_frail {
                    (card.block as f64 + next.dexterity as f64 * FRAIL_MULT + 1e-6).floor() as i64
                } else if next.frail {
                    ((card.block + next.dexterity).max(0) as f64 * FRAIL_MULT + 1e-6).floor() as i64
                } else {
                    card.block + next.dexterity
                };
                next.block += block.max(0);
            }

            // Damage resolves hit by hit: reflect, then block, then Slippery/HardToKill/HardenedShell caps.
            if card.deals_damage() {
                let targets: Vec<usize> = match target {
                    Some(t) => vec![t],
                    None if card.aoe => (0..self.enemies.len())
                        .filter(|&i| self.enemies[i].hittable)
                        .collect(),
                    None => Vec::new(),
                };
                for t in targets {
                    if !self.enemies[t].hittable || next.enemies[t].hp <= 0 {
                        continue;
                    }
                    let per_hit = self.hit_damage(&next, card, t);
                    let guard = self.enemies[t].guard;
                    let mut damaged = false;
                    let mut unblocked = false;
                    for _ in 0..hits.min(64) {
                        if next.enemies[t].hp <= 0 {
                            break;
                        }
                        if card.powered && !card.osty_attack && guard.reflect > 0 {
                            let absorbed = next.block.min(guard.reflect);
                            next.block -= absorbed;
                            let back_hp = guard.reflect - absorbed;
                            if back_hp > 0 && !apply_hp_loss(&mut next, back_hp) {
                                return None;
                            }
                        }
                        let enemy = &mut next.enemies[t];
                        let absorbed = enemy.block.min(per_hit);
                        enemy.block -= absorbed;
                        let mut loss = per_hit - absorbed;
                        if enemy.slippery_left > 0 && loss > 0 {
                            loss = loss.min(1);
                            enemy.slippery_left -= 1;
                        }
                        if let Some(cap) = guard.hp_loss_cap {
                            loss = loss.min(cap);
                        }
                        if let Some(rem) = enemy.hardened_shell_left.as_mut() {
                            if loss > 0 {
                                loss = loss.min(*rem);
                                *rem -= loss;
                            }
                        }
                        let was_alive = enemy.hp > 0;
                        enemy.hp = (enemy.hp - loss).max(0);
                        damaged |= per_hit > 0;
                        unblocked |= loss > 0;
                        // Reflect returns what its block stopped; Explosive goes off on death. Both hit block first.
                        let mut back = 0;
                        if card.powered && !card.osty_attack && guard.reflect_blocked {
                            back += absorbed;
                        }
                        if was_alive && next.enemies[t].hp == 0 {
                            back += guard.explosive;
                        }
                        if back > 0 {
                            let soaked = next.block.min(back);
                            next.block -= soaked;
                            let back_hp = back - soaked;
                            if back_hp > 0 && !apply_hp_loss(&mut next, back_hp) {
                                return None;
                            }
                        }
                    }
                    // Curl Up and Skittish raise block once the card has finished resolving.
                    let enemy = &mut next.enemies[t];
                    if card.powered && !card.potion && enemy.hp > 0 {
                        if enemy.curl_up_ready && damaged {
                            enemy.block += guard.curl_up;
                            enemy.curl_up_ready = false;
                        }
                        if enemy.skittish_ready && unblocked {
                            enemy.block += guard.skittish;
                            enemy.skittish_ready = false;
                        }
                    }
                }
            }

            // Powered attack cards consume Pen Nib (including Osty attacks); non-Osty attacks consume Vigor.
            if card.powered && !card.potion && card.deals_damage() {
                if !card.osty_attack {
                    next.vigor = 0;
                }
                if self.pen_nib_active {
                    next.pen_nib_used = true;
                }
            }

            // Powers land after the damage, matching the OnPlay order of cards like Bash and Uppercut.
            for &(effect, to) in &card.effects {
                let enemies: Vec<usize> = match to {
                    ApplyTo::Target => target.into_iter().collect(),
                    ApplyTo::AllEnemies => (0..self.enemies.len())
                        .filter(|&i| self.enemies[i].hittable)
                        .collect(),
                    ApplyTo::Player => Vec::new(),
                };
                match effect {
                    Effect::EnemyVulnerable => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else {
                                next.enemies[i].vulnerable = true;
                            }
                        }
                    }
                    Effect::EnemyWeak => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else {
                                next.enemies[i].weak = true;
                            }
                        }
                    }
                    Effect::EnemyStrength(n) => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if n < 0 && next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else {
                                next.enemies[i].strength_delta += n;
                            }
                        }
                    }
                    Effect::EnemyPoison(n) => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if n > 0 && next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else if n > 0 {
                                next.enemies[i].poison += n;
                            }
                        }
                    }
                    Effect::EnemyDoom(n) => {
                        for i in enemies {
                            if next.enemies[i].hp <= 0 { continue; }
                            if n > 0 && next.enemies[i].artifact > 0 {
                                next.enemies[i].artifact -= 1;
                            } else if n > 0 {
                                next.enemies[i].doom += n;
                            }
                        }
                    }
                    Effect::SelfVigor(n) => next.vigor += n,
                    Effect::SelfStrength(n) => next.strength += n,
                    Effect::SelfDexterity(n) => next.dexterity += n,
                    Effect::SelfWeak => next.weak = true,
                    Effect::SelfVulnerable => next.vulnerable = true,
                    Effect::SelfFrail => next.frail = true,
                }
            }
            if !self.no_energy_gain {
                next.energy += card.energy_gain;
            }
            next.stars += card.star_gain;
            if card.skill {
                for (enemy, sim) in next.enemies.iter_mut().zip(&self.enemies) {
                    if enemy.hp > 0 {
                        enemy.strength_delta += sim.guard.enrage;
                    }
                }
            }
        }
        Some(next)
    }
}

#[derive(Clone, Debug, Default)]
pub struct TacticalAnalysis {
    pub incoming_damage: i64,
    pub current_block: i64,
    pub unblocked_incoming: i64,
    pub min_damage_taken: i64,
    pub max_total_block: i64,
    pub max_single_target_damage: i64,
    pub killable_enemies: Vec<String>,
    pub next_turn_guaranteed_damage: i64,
    pub next_turn_max_damage: i64,
    pub next_turn_no_attack_enemies: Vec<String>,
    pub next_turn_heavy_threat_enemies: Vec<String>,
    pub allies_acting: usize,
    pub allies_total: usize,
    pub lethal_plan: Option<CombatPlan>,
    lethal_choices: Vec<(usize, CombatPlan)>,
    pub card_previews: HashMap<String, String>,
    pub safety_warning: Option<String>,
    /// The search hit its node budget, so min/max figures are estimates (a found lethal is still exact).
    pub truncated: bool,
    pub(super) uncertain_effects: bool,
    /// Playable cards the simulation did not consider.
    pub excluded_cards: Vec<String>,
}

impl TacticalAnalysis {
    pub fn to_prompt_json(&self) -> Value {
        // Keys use neutral game vocabulary ("defeat", "clear") rather than "kill"/"lethal": provider safety
        // classifiers have rejected combat prompts whose framing read like real-world violence.
        let mut obj = json!({
            "incomingDamage": self.incoming_damage,
            "currentBlock": self.current_block,
            "unblockedIncoming": self.unblocked_incoming,
            "clearFound": self.lethal_plan.is_some(),
            "minDamageTaken": self.min_damage_taken,
            "maxTotalBlock": self.max_total_block,
            "maxSingleTargetDamage": self.max_single_target_damage,
            "defeatableEnemies": self.killable_enemies,
        });
        let refs = |steps: &[CombatStep]| -> Vec<Value> {
            steps.iter().map(|step| json!({"ref": step.key, "target": step.target})).collect()
        };
        if let Some(plan) = &self.lethal_plan {
            // Hand the verified, ordered clearing line to the model so it confirms it instead of rediscovering it.
            obj["clearSteps"] = json!(refs(&plan.steps));
        }
        if !self.lethal_choices.is_empty() {
            obj["clearChoices"] = json!(self.lethal_choices.iter().map(|(potions, p)| json!({
                "steps": refs(&p.steps), "hpLoss": p.outcome.as_ref().map(|o| o.expected_damage_taken),
                "potions": potions
            })).collect::<Vec<_>>());
        }
        if self.truncated || self.uncertain_effects {
            obj["tacticsEstimated"] = json!(true);
        }
        if !self.excluded_cards.is_empty() {
            // The clear/mitigation figures ignore these cards; the model may still find value in them.
            obj["notSimulated"] = json!(self.excluded_cards);
        }
        if self.allies_total > 0 {
            obj["alliesActing"] = json!(self.allies_acting);
            obj["alliesTotal"] = json!(self.allies_total);
        }
        if self.next_turn_max_damage > 0
            || !self.next_turn_no_attack_enemies.is_empty()
            || !self.next_turn_heavy_threat_enemies.is_empty()
        {
            obj["nextTurnGuaranteedDamage"] = json!(self.next_turn_guaranteed_damage);
            obj["nextTurnMaxDamage"] = json!(self.next_turn_max_damage);
            obj["nextTurnNoAttackEnemies"] = json!(self.next_turn_no_attack_enemies);
            obj["nextTurnHeavyThreatEnemies"] = json!(self.next_turn_heavy_threat_enemies);
        }
        obj
    }

    pub fn to_hud_json(&self) -> Value {
        let lethal_steps = self
            .lethal_plan
            .as_ref()
            .map(|p| p.steps.as_slice())
            .unwrap_or(&[]);
        json!({
            "incomingDamage": self.incoming_damage,
            "currentBlock": self.current_block,
            "unblockedIncoming": self.unblocked_incoming,
            "minDamageTaken": self.min_damage_taken,
            "maxTotalBlock": self.max_total_block,
            "nextTurnGuaranteedDamage": self.next_turn_guaranteed_damage,
            "nextTurnMaxDamage": self.next_turn_max_damage,
            "killableEnemies": self.killable_enemies,
            "alliesActing": self.allies_acting,
            "alliesTotal": self.allies_total,
            "lethalFound": self.lethal_plan.is_some(),
            "lethalSteps": lethal_steps,
            "lethalOutcome": self.lethal_plan.as_ref().and_then(|p| p.outcome.as_ref()),
            "cardPreviews": self.card_previews,
            "safetyWarning": self.safety_warning,
            "estimated": self.truncated || self.uncertain_effects,
            "excludedCards": self.excluded_cards,
        })
    }
}

/// How an enemy's next-turn hit differs from the value the bridge computed now: debuffs with one stack
/// left expire at the end of the coming enemy turn, and Ritual adds Strength before the next attack.
struct NextTurnShift {
    /// Multiplier removed because it expires (1.0 when nothing expires).
    expiring: f64,
    /// Multiplier that stays on next turn's hits.
    staying: f64,
    ritual: i64,
}

impl NextTurnShift {
    pub(super) fn new(enemy: &Value, run: &Value, vulnerable_mult: f64, weak_mult: f64) -> Self {
        let mut shift = Self { expiring: 1.0, staying: 1.0, ritual: power_amount(&enemy["powers"], "RITUAL") };
        let mut part = |amount: i64, mult: f64| match amount {
            0 => {}
            1 => shift.expiring *= mult,
            _ => shift.staying *= mult,
        };
        part(power_amount(&enemy["powers"], "WEAK"), weak_mult);
        part(power_amount(&run["powers"], "VULNERABLE"), vulnerable_mult);
        shift
    }

    pub(super) fn total(&self, now: i64, hits: i64, total_hits: i64) -> i64 {
        if now <= 0 {
            return 0;
        }
        let denom = if self.expiring.is_finite() && self.expiring > 1e-6 {
            self.expiring
        } else {
            1.0
        };
        if total_hits > hits {
            let base = now as f64 / denom;
            (base + self.ritual as f64 * total_hits as f64 * self.staying)
                .clamp(0.0, i64::MAX as f64)
                .round() as i64
        } else {
            self.hit(now).saturating_mul(hits.max(0))
        }
    }

    pub(super) fn hit(&self, now: i64) -> i64 {
        if now <= 0 {
            return 0;
        }
        let denom = if self.expiring.is_finite() && self.expiring > 1e-6 {
            self.expiring
        } else {
            1.0
        };
        let base = now as f64 / denom;
        (base + self.ritual as f64 * self.staying)
            .clamp(0.0, i64::MAX as f64)
            .round() as i64
    }
}

fn power_kind(id: &str) -> &str {
    id.strip_suffix("_POWER").unwrap_or(id)
}

pub(super) fn power_amount(powers: &Value, needle: &str) -> i64 {
    powers
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| power_kind(s(p, "id")) == needle)
        .map(|p| number(p, "amount").unwrap_or(0).max(0))
        .sum()
}

/// Match the exact model id, accepting the game’s optional _POWER suffix.
pub(super) fn has_power(powers: &Value, needle: &str) -> bool {
    powers
        .as_array()
        .is_some_and(|ps| ps.iter().any(|p| power_kind(s(p, "id")) == needle))
}

/// Player powers that either are modeled in `Sim`, are already baked into card previews, or only fire
/// outside single-turn card-play resolution (turn start/end, draw, passive) without breaking lethal math.
pub(super) fn is_safe_player_power(id: &str) -> bool {
    matches!(
        id,
        "STRENGTH"
            | "DEXTERITY"
            | "WEAK"
            | "VULNERABLE"
            | "FRAIL"
            | "BUFFER"
            | "PLATING"
            | "VIGOR"
            | "NO_BLOCK"
            | "ACCURACY"
            | "BARRICADE"
            | "BLUR"
            | "FOCUS"
            | "LOOP"
            | "DEMON_FORM"
            | "NOXIOUS_FUMES"
            | "TOOLS_OF_THE_TRADE"
            | "MACHINE_LEARNING"
            | "DARK_EMBRACE"
            | "FEEL_NO_PAIN"
            | "METALLICIZE"
            | "THORNS"
            | "RITUAL"
            | "DRAW_CARDS_NEXT_TURN"
            | "NO_DRAW"
            | "NO_ENERGY_GAIN"
            | "RETAIN_HAND"
            | "BIASED_COGNITION"
            | "WRAITH_FORM"
            | "DOUBLE_DAMAGE"
            | "CALCIFY"
            | "FASTEN"
            | "SHADOW_STEP"
            | "CLARITY"
            | "FURNACE"
            | "ARCHERY"
            | "COOLANT"
            | "PREP_TIME"
            | "RAMPART"
            | "PALE_BLUE_DOT"
            | "ENTANGLED"
            | "HEXED"
            | "AMNESIA"
            | "ENNUI"
            | "MIND_ROT"
            | "TYRANNY"
            | "PYRE"
            | "DEMESNE"
            | "FRIENDSHIP"
            | "WASTE_AWAY"
            | "AGGRESSION"
            | "FERAL"
            | "HIDDEN_ROOTS"
            | "NEUROSURGE"
            | "CONSTRICT"
            | "ORBIT"
            | "CORROSIVE_WAVE"
            | "CONSUMING_SHADOW"
            | "HAILSTORM"
            | "THE_BOMB"
            | "DIE_FOR_YOU"
            | "WUPPYS_LOYALTY"
    )
}

/// Classify enemy powers: model the ones with plain numeric effects, allow passive/non-lethal-breaking ones,
/// and distrust kills through revive/split/reactive/unknown powers.
pub(super) fn enemy_guard(enemy: &Value) -> EnemyGuard {
    let cap = |guard: &mut EnemyGuard, limit: i64| {
        guard.hp_loss_cap = Some(guard.hp_loss_cap.map_or(limit, |c: i64| c.min(limit)));
    };
    let mut guard = EnemyGuard::default();
    for p in items(enemy, "powers") {
        let id = power_kind(s(p, "id"));
        let amount = number(p, "amount").unwrap_or(0).max(0);
        // Amount-driven powers without an amount cannot be simulated safely.
        let needs_amount = |guard: &mut EnemyGuard| {
            if amount == 0 {
                guard.untrusted = true;
            }
        };
        if id == "INTANGIBLE" {
            guard.intangible = true;
        } else if id == "HARD_TO_KILL" {
            needs_amount(&mut guard);
            cap(&mut guard, amount);
        } else if id == "SLIPPERY" {
            needs_amount(&mut guard);
            guard.slippery_stacks += amount;
        } else if id == "HARDENED_SHELL" {
            // Remaining cap can legitimately be 0 once exhausted this turn; only flag missing amount.
            if number(p, "amount").is_none() {
                guard.untrusted = true;
            } else {
                guard.hardened_shell = Some(guard.hardened_shell.map_or(amount, |c| c.min(amount)));
            }
        } else if id == "ENRAGE" {
            guard.enrage += amount;
        } else if id == "CURL_UP" {
            needs_amount(&mut guard);
            guard.curl_up += amount;
        } else if id == "SKITTISH" {
            if p["triggered"] != true {
                needs_amount(&mut guard);
                guard.skittish += amount;
            }
        } else if id == "REGEN" {
            guard.regen += amount;
        } else if id == "THORNS"
            || id == "FLAME_BARRIER"
            || id == "SHARP_HIDE"
            || id == "SPIKY"
        {
            needs_amount(&mut guard);
            guard.reflect += amount;
        } else if id == "REFLECT" {
            guard.reflect_blocked = true;
        } else if id == "EXPLOSIVE" {
            needs_amount(&mut guard);
            guard.explosive += amount;
        } else if !matches!(
            id,
            "STRENGTH"
                | "WEAK"
                | "VULNERABLE"
                | "RITUAL"
                | "POISON"
                | "DOOM"
                | "ARTIFACT"
                | "MINION"
                | "IMPALED"
                | "STRANGLE"
                | "SLOW"
                | "TRACKING"
                | "LOCK_ON"
                | "HEX"
                | "BARRICADE"
                | "BLUR"
                | "BURROWED"
                | "PLATING"
                | "METALLICIZE"
                | "CONSTRICT"
                | "DEMON_FORM"
                | "TERRITORIAL"
                | "HIGH_VOLTAGE"
                | "HATCH"
                | "COUNTDOWN"
                | "SLOTH"
                | "NO_BLOCK"
                | "FRAIL"
                | "VIGOR"
                | "FOCUS"
                | "DEBILITATE"
        ) {
            guard.untrusted = true;
        }
    }
    guard
}

/// Cards and potions whose results the simulator can reproduce exactly (no draws, randomness or X costs).
fn is_deterministic_sim_option(opt: &Value) -> bool {
    match s(opt, "kind") {
        "card" => {}
        "potion" => {
            if number(opt, "damage").is_none()
                && number(opt, "block").is_none()
                && items(opt, "applies").is_empty()
                && number(opt, "energyGain").is_none()
                && number(opt, "starGain").is_none()
            {
                return false;
            }
        }
        _ => return false,
    }
    // X-cost cards are simulated only when their X is a plain hit count.
    let x_hits = opt["xHits"] == true;
    if (opt["costX"] == true || opt["costsX"] == true) && !x_hits || opt["starCostX"] == true {
        return false;
    }
    if opt["effectsIncomplete"] == true || number(opt, "draw").is_some_and(|n| n > 0) {
        return false;
    }
    // Self HP loss is simulated when the bridge read its amount from the card's code.
    let pays_hp = number(opt, "selfHpLoss").is_some();
    let desc = s(opt, "description").to_ascii_lowercase();
    if opt["effectsIncomplete"].is_null() && (desc.contains("discard")
        || desc.contains("버립니다")
        || desc.contains("버리고")
        || !pays_hp && desc.contains("lose ") && desc.contains("hp")
        || !pays_hp && desc.contains("체력을") && desc.contains("잃"))
    {
        return false;
    }
    x_hits || number(opt, "cost").unwrap_or(-1) >= 0
}

/// Read the bridge's per-enemy damage breakdown, falling back to plain numbers from older bridges.
fn hit_models(opt: &Value, enemies: &[SimEnemy]) -> Vec<HitModel> {
    let base = number(opt, "damage").unwrap_or(0).max(0);
    enemies
        .iter()
        .map(|e| {
            let now = number(&opt["damageByTarget"], &e.id).unwrap_or(base).max(0);
            let parts = opt["damageModel"][e.id.as_str()].as_array();
            let additive = parts.and_then(|p| p.first()).and_then(Value::as_f64);
            let multiplier = parts
                .and_then(|p| p.get(1))
                .and_then(Value::as_f64)
                .unwrap_or(1.0);
            let cap = parts.and_then(|p| p.get(2)).and_then(Value::as_i64);
            // Keep the breakdown only when it reproduces the game's own number.
            let additive = additive.filter(|a| {
                let rebuilt = (a.max(0.0) * multiplier + 1e-6).floor() as i64;
                cap.map_or(rebuilt, |c| rebuilt.min(c)) == now
            });
            HitModel {
                now,
                additive,
                multiplier,
                cap,
            }
        })
        .collect()
}

/// Return a modeled effect only when its receiver and power are known.
pub(super) fn effect_of(apply: &Value, targeted: bool, _aoe: bool, self_target: bool) -> Option<(Effect, ApplyTo)> {
    let power = power_kind(s(apply, "power"));
    let amount = number(apply, "amount").unwrap_or(0);
    let to = match s(apply, "to") {
        "self" => ApplyTo::Player,
        "allEnemies" => ApplyTo::AllEnemies,
        "target" if targeted => ApplyTo::Target,
        // A potion's chosen creature is the player when it targets the player side (Strength Potion).
        "target" if self_target => ApplyTo::Player,
        "target" => return None,
        // Loop variables, random picks or other players: not something the simulator can place.
        "other" => return None,
        _ => return None,
    };
    let effect = match (power, to) {
        ("STRENGTH", ApplyTo::Player) => Effect::SelfStrength(amount),
        ("DEXTERITY", ApplyTo::Player) => Effect::SelfDexterity(amount),
        ("VIGOR", ApplyTo::Player) => Effect::SelfVigor(amount),
        ("STRENGTH", _) => Effect::EnemyStrength(amount),
        ("POISON", ApplyTo::Target | ApplyTo::AllEnemies) if amount > 0 => Effect::EnemyPoison(amount),
        ("DOOM", ApplyTo::Target | ApplyTo::AllEnemies) if amount > 0 => Effect::EnemyDoom(amount),
        ("WEAK", ApplyTo::Player) => Effect::SelfWeak,
        ("VULNERABLE", ApplyTo::Player) => Effect::SelfVulnerable,
        ("FRAIL", ApplyTo::Player) => Effect::SelfFrail,
        ("VULNERABLE", _) => Effect::EnemyVulnerable,
        ("WEAK", _) => Effect::EnemyWeak,
        _ => return None,
    };
    // A branch in the card's code can skip this effect: never count on a conditional benefit,
    // but keep conditional drawbacks so the plan stays on the safe side.
    if apply["conditional"] == true && is_beneficial(effect) {
        return None;
    }
    Some((effect, to))
}

/// Effects that help the player; conditional ones are dropped instead of assumed.
fn is_beneficial(effect: Effect) -> bool {
    match effect {
        Effect::EnemyVulnerable
        | Effect::EnemyWeak
        | Effect::EnemyPoison(_)
        | Effect::EnemyDoom(_)
        | Effect::SelfVigor(_) => true,
        Effect::EnemyStrength(n) => n < 0,
        Effect::SelfStrength(n) | Effect::SelfDexterity(n) => n > 0,
        Effect::SelfWeak | Effect::SelfVulnerable | Effect::SelfFrail => false,
    }
}

/// Build the turn simulator from a combat frame; `limit` caps how many plays it considers.
pub(super) fn build_sim(frame: &Value, limit: usize) -> Sim {
    let run = &frame["run"];
    let self_powers = &run["powers"];
    let enemy_vulnerable_mult = run["enemyVulnerableMultiplier"].as_f64().unwrap_or(1.5);
    let enemy_weak_mult = run["enemyWeakMultiplier"].as_f64().unwrap_or(0.75);
    let mut enemies = Vec::new();
    for e in items(frame, "enemies") {
        let id = s(e, "id").to_owned();
        let hp = number(e, "hp").unwrap_or(0);
        if id.is_empty() || hp <= 0 {
            continue;
        }
        let max_hp = number(e, "maxHp").unwrap_or(hp).max(hp);
        let guard = enemy_guard(e);
        let mut attack_intents: Vec<(i64, i64)> = items(e, "intents")
            .iter()
            .filter_map(|intent| {
                let d = number(intent, "damage")?;
                let h = number(intent, "hits").unwrap_or(1).max(1);
                Some((d.max(0), h))
            })
            .collect();
        if attack_intents.is_empty() {
            if let Some(dmg) = number(e, "damage") {
                let hits = number(e, "hits").unwrap_or(1).max(1);
                if dmg > 0 || s(e, "intent").contains("Attack") {
                    attack_intents.push((dmg.max(0), hits));
                }
            }
        }
        let secondary = e["isSecondary"] == true || has_power(&e["powers"], "MINION");
        let hittable = e["hittable"] != false;
        let vuln_mult = e["vulnerableMultiplier"].as_f64().unwrap_or(enemy_vulnerable_mult);
        let weak_mult = e["weakMultiplier"].as_f64().unwrap_or(enemy_weak_mult);
        enemies.push(SimEnemy {
            id,
            name: name(e).to_owned(),
            hp,
            max_hp,
            block: number(e, "block").unwrap_or(0).max(0),
            attack_intents,
            vulnerable: has_power(&e["powers"], "VULNERABLE"),
            weak: has_power(&e["powers"], "WEAK"),
            vulnerable_mult: vuln_mult,
            weak_mult,
            hittable,
            secondary,
            initial_artifact: power_amount(&e["powers"], "ARTIFACT"),
            initial_poison: power_amount(&e["powers"], "POISON"),
            initial_doom: power_amount(&e["powers"], "DOOM"),
            guard,
        });
    }
    let id_to_idx: HashMap<&str, usize> = enemies
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();

    let self_key = items(frame, "allies")
        .iter()
        .find(|a| a["isSelf"] == true)
        .map(|a| s(a, "id").to_owned());
    let mut cards = Vec::new();
    let mut excluded = Vec::new();
    for opt in items(frame, "options") {
        let kind = s(opt, "kind");
        if !matches!(kind, "card" | "potion") || !legal(opt, run, "combat") {
            continue;
        }
        // Playable cards the simulator cannot reproduce are listed so the HUD can say what it left out.
        let excluded_name = name(opt);
        if !is_deterministic_sim_option(opt) {
            excluded.push(excluded_name.to_owned());
            continue;
        }
        let target_type = s(opt, "target");
        // A random target is only predictable while a single hittable enemy is left; then it behaves like AoE.
        if target_type == "RandomEnemy" && enemies.iter().filter(|e| e.hittable).count() != 1 {
            excluded.push(excluded_name.to_owned());
            continue;
        }
        let aoe = target_type == "AllEnemies" || target_type == "RandomEnemy";
        let targeted = target_type == "AnyEnemy";
        let hits = number(opt, "hits").unwrap_or(1).max(1);
        let has_block = number(opt, "block").is_some();
        let block = number(opt, "block").unwrap_or(0).max(0);
        let models = hit_models(opt, &enemies);
        let has_damage = models.iter().any(|m| m.now > 0 || m.additive.is_some());
        let effects: Option<Vec<_>> = items(opt, "applies").iter()
            .map(|a| effect_of(a, targeted, aoe, kind == "potion" && matches!(target_type, "Self" | "AnyPlayer")))
            .collect();
        let Some(effects) = effects else {
            excluded.push(excluded_name.to_owned());
            continue;
        };
        // A player-side pick is aimed at the player; skip it when the player is not a valid pick.
        let fixed_target = if matches!(target_type, "AnyPlayer" | "AnyAlly") {
            match &self_key {
                Some(me) if items(opt, "targets").iter().any(|t| t.as_str() == Some(me)) => Some(me.clone()),
                _ => {
                    excluded.push(excluded_name.to_owned());
                    continue;
                }
            }
        } else {
            None
        };
        let energy_gain = number(opt, "energyGain").unwrap_or(0).max(0);
        let star_gain = number(opt, "starGain").unwrap_or(0).max(0);
        let x_hits = opt["xHits"] == true && has_damage;
        if !has_damage && !has_block && effects.is_empty() && energy_gain == 0 && star_gain == 0 {
            excluded.push(excluded_name.to_owned());
            continue;
        }
        let valid_targets: Vec<usize> = if targeted {
            items(opt, "targets")
                .iter()
                .filter_map(|t| t.as_str().and_then(|id| id_to_idx.get(id).copied()))
                .filter(|&i| enemies[i].hittable)
                .collect()
        } else {
            Vec::new()
        };
        if targeted && valid_targets.is_empty() {
            excluded.push(excluded_name.to_owned());
            continue;
        }
        let play_count = 1 + number(opt, "replay").unwrap_or(0).max(0);
        let osty_attack = opt["ostyAttack"] == true;
        cards.push(SimCard {
            key: key(opt).to_owned(),
            label_base: name(opt).to_owned(),
            cost: if x_hits { 0 } else { number(opt, "cost").unwrap_or(0).max(0) },
            star_cost: number(opt, "starCost").unwrap_or(0).max(0),
            hits,
            play_count,
            block,
            has_block,
            aoe,
            targeted,
            potion: kind == "potion",
            skill: s(opt, "cardType") == "Skill",
            powered: opt["powered"].as_bool().unwrap_or(kind == "card"),
            osty_attack,
            valid_targets,
            rank: (number(opt, "damage").unwrap_or(0).max(0) * hits + block) * play_count,
            hit_models: if has_damage { models } else { Vec::new() },
            effects,
            energy_gain,
            star_gain,
            self_hp_loss: number(opt, "selfHpLoss").unwrap_or(0).max(0),
            x_hits,
            x_bonus: number(opt, "xBonus").unwrap_or(0),
            fixed_target,
        });
    }
    // Strongest plays first; setup cards stay in because order now matters. Identical copies end up adjacent.
    cards.sort_by(|a, b| {
        b.rank
            .cmp(&a.rank)
            .then_with(|| a.potion.cmp(&b.potion))
            .then_with(|| a.cost.cmp(&b.cost))
            .then_with(|| a.key.cmp(&b.key))
    });
    for dropped in cards.iter().skip(limit.min(31)) {
        excluded.push(dropped.label_base.clone());
    }
    cards.truncate(limit.min(31));
    let mut seen_names = std::collections::HashSet::new();
    excluded.retain(|n| seen_names.insert(n.clone()));
    // Re-sort so identical copies are adjacent for duplicate pruning, keeping the rank order otherwise.
    let mut grouped: Vec<SimCard> = Vec::with_capacity(cards.len());
    for card in cards {
        match grouped.iter().rposition(|c| c.same_play(&card)) {
            Some(pos) => grouped.insert(pos + 1, card),
            None => grouped.push(card),
        }
    }

    Sim {
        player_known: items(run, "powers")
            .iter()
            .all(|p| is_safe_player_power(power_kind(s(p, "id")))),
        hp: number(run, "hp").unwrap_or(50).max(1),
        enemies,
        cards: grouped,
        self_weak: has_power(self_powers, "WEAK"),
        self_vulnerable: has_power(self_powers, "VULNERABLE"),
        self_frail: has_power(self_powers, "FRAIL"),
        no_block: has_power(self_powers, "NO_BLOCK"),
        no_energy_gain: has_power(self_powers, "NO_ENERGY_GAIN"),
        constrict: power_amount(self_powers, "CONSTRICT"),
        pay_energy_with_stars: run["payEnergyWithStars"] == true,
        pen_nib_active: run["penNibActive"] == true,
        vigor: power_amount(self_powers, "VIGOR"),
        excluded,
        buffer: power_amount(self_powers, "BUFFER"),
        end_turn_block: power_amount(self_powers, "PLATING") + number(run, "endTurnBlock").unwrap_or(0).max(0),
        orichalcum_block: number(run, "orichalcumBlock").unwrap_or(0).max(0),
        osty_soak: number(run, "ostySoak").unwrap_or(0).max(0),
        osty_pre_block_soak: number(run, "ostyPreBlockSoak").unwrap_or(0).max(0),
        tungsten_rod: number(run, "tungstenRod").unwrap_or(0).max(0),
        beating_remnant_left: number(run, "beatingRemnantLeft").map(|v| v.max(0)),
    }
}

struct KillLine {
    potions: usize,
    pub(super) hp_lost: i64,
    pub(super) energy: i64,
    plays: Vec<(usize, Option<usize>)>,
}

impl KillLine {
    pub(super) fn dominates(&self, potions: usize, hp_lost: i64, steps: usize, energy: i64) -> bool {
        self.potions <= potions
            && self.hp_lost <= hp_lost
            && ((self.potions, self.hp_lost) != (potions, hp_lost)
                || (self.plays.len(), -self.energy) <= (steps, -energy))
    }
}

/// Depth-first search over play *orders*; boards reached again at the same or a shallower depth are skipped,
/// so orders that do not matter collapse while orders that do (debuffs, Strength, reactive powers) stay distinct.
struct Search<'a> {
    sim: &'a Sim,
    seen: HashMap<Board, usize>,
    nodes: usize,
    truncated: bool,
    kill_lines: Vec<KillLine>,
    min_taken: i64,
    max_block: i64,
    max_single: i64,
    killed: Vec<bool>,
}

impl Search<'_> {
    pub(super) fn visit(&mut self, board: &Board, path: &mut Vec<(usize, Option<usize>)>) {
        if self.nodes >= MAX_NODES {
            self.truncated = true;
            return;
        }
        self.nodes += 1;
        self.max_block = self.max_block.max(board.block);
        let total_taken = self.sim.taken(board);
        self.min_taken = self.min_taken.min(total_taken);
        let has_primary = self.sim.enemies.iter().any(|e| !e.secondary);
        let mut all_dead = true;
        let mut all_stopped_before_attack = true;
        for (i, (enemy, start)) in board.enemies.iter().zip(&self.sim.enemies).enumerate() {
            let dealt = (start.hp + start.block) - (enemy.hp + enemy.block).max(0);
            self.max_single = self.max_single.max(dealt);
            if enemy.dies_this_round(start) {
                self.killed[i] = true;
            }
            if !has_primary || !start.secondary {
                if !enemy.dies_this_round(start) {
                    all_dead = false;
                }
                if !enemy.dies_before_attacking() {
                    all_stopped_before_attack = false;
                }
            }
        }
        if all_dead && total_taken < self.sim.hp {
            if !self.kill_lines.iter().any(|line| line.dominates(board.potions, total_taken, path.len(), board.energy)) {
                let candidate = KillLine { potions: board.potions, hp_lost: total_taken,
                    energy: board.energy, plays: path.clone() };
                self.kill_lines.retain(|line| !candidate.dominates(line.potions, line.hp_lost, line.plays.len(), line.energy));
                self.kill_lines.push(candidate);
            }
            // Stop exploring once every primary enemy dies before attacking (HP 0 or Poison),
            // except at depth 0 so max_block / max_single stats still explore the hand.
            if all_stopped_before_attack && !path.is_empty() {
                return;
            }
        }
        if path.len() >= MAX_SIM_STEPS {
            return;
        }
        let sim = self.sim;
        for ci in 0..sim.cards.len() {
            if board.used & (1u32 << ci) != 0 {
                continue;
            }
            let card = &sim.cards[ci];
            // Identical copies are interchangeable: always spend the lower-indexed copy first.
            if ci > 0 && board.used & (1u32 << (ci - 1)) == 0 && sim.cards[ci - 1].same_play(card) {
                continue;
            }
            let targets: Vec<Option<usize>> = if card.targeted {
                card.valid_targets
                    .iter()
                    .copied()
                    .filter(|&t| board.enemies[t].hp > 0)
                    .map(Some)
                    .collect()
            } else {
                vec![None]
            };
            for target in targets {
                let Some(next) = sim.play(board, ci, target) else {
                    continue;
                };
                let depth = path.len() + 1;
                if self.seen.get(&next).is_some_and(|&d| d <= depth) {
                    continue;
                }
                self.seen.insert(next.clone(), depth);
                path.push((ci, target));
                self.visit(&next, path);
                path.pop();
            }
        }
    }
}

thread_local! {
    /// The HUD, the coach and the prompt builder analyze the same frame repeatedly (sometimes in both languages);
    /// keep up to two cached entries so an internal Korean/English check never evicts the UI language entry.
    static LAST_ANALYSIS: std::cell::RefCell<Vec<(Value, bool, TacticalAnalysis)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub fn analyze(frame: &Value, en: bool) -> TacticalAnalysis {
    if let Some(hit) = LAST_ANALYSIS.with(|last| {
        last.borrow()
            .iter()
            .find(|(f, e, _)| *e == en && f == frame)
            .map(|(_, _, a)| a.clone())
    }) {
        return hit;
    }
    let analysis = analyze_uncached(frame, en);
    LAST_ANALYSIS.with(|last| {
        let mut cache = last.borrow_mut();
        cache.retain(|(_, e, _)| *e != en);
        cache.push((frame.clone(), en, analysis.clone()));
        if cache.len() > 2 {
            cache.remove(0);
        }
    });
    analysis
}

fn analyze_uncached(frame: &Value, en: bool) -> TacticalAnalysis {
    let run = &frame["run"];
    let hp = number(run, "hp").unwrap_or(50).max(1);
    let energy = number(run, "energy").unwrap_or(0).max(0);
    let stars = number(run, "stars").unwrap_or(0).max(0);
    let current_block = number(run, "block").unwrap_or(0).max(0);

    // Next-turn threat from the bridge's enemy move patterns.
    let mut next_turn_guaranteed_damage = 0i64;
    let mut next_turn_max_damage = 0i64;
    let mut next_turn_no_attack_enemies = Vec::new();
    let mut next_turn_heavy_threat_enemies = Vec::new();
    for e in items(frame, "enemies") {
        let id = s(e, "id");
        if id.is_empty() || number(e, "hp").unwrap_or(0) <= 0 {
            continue;
        }
        let Some(pattern) = e.get("pattern").filter(|p| p.is_object()) else {
            continue;
        };
        let threat = &pattern["threat"];
        let weak_mult = e["weakMultiplier"]
            .as_f64()
            .or_else(|| run["enemyWeakMultiplier"].as_f64())
            .unwrap_or(0.75);
        let shift = NextTurnShift::new(e, run, SELF_VULNERABLE_MULT, weak_mult);
        let totals: Vec<i64> = items(pattern, "next")
            .iter()
            .filter_map(|m| {
                let d = number(m, "damage")?;
                let hits = number(m, "hits").unwrap_or(1).max(1);
                let total_hits = number(m, "totalHits").unwrap_or(hits).max(hits);
                Some(shift.total(d.max(0), hits, total_hits))
            })
            .collect();
        let max_next = if !totals.is_empty() {
            totals.iter().copied().max().unwrap_or(0)
        } else {
            number(threat, "nextMaxDamage").unwrap_or(0).max(0)
        };
        next_turn_max_damage += max_next;
        let guaranteed_atk = threat["nextGuaranteedAttack"] == true;
        if guaranteed_atk {
            next_turn_guaranteed_damage += totals.iter().copied().min().unwrap_or(max_next);
        }
        if threat["nextNoAttack"] == true {
            next_turn_no_attack_enemies.push(id.to_owned());
        }
        // The bridge owns the heavy-threat rule (it scales with player HP); older bridges fall back here.
        let heavy = match threat["heavy"].as_bool() {
            Some(heavy) => heavy,
            None => (guaranteed_atk && max_next >= 16) || threat["nextHeavyDebuff"] == true,
        };
        if heavy {
            next_turn_heavy_threat_enemies.push(id.to_owned());
        }
    }

    let sim = build_sim(frame, MAX_SIM_CARDS);
    let incoming_damage: i64 = sim.enemies.iter().map(SimEnemy::total_intent_damage).sum();
    let unblocked_incoming = (incoming_damage - current_block).max(0);
    // With no plays at all: end-of-turn block and Buffer already soften the hit.
    let idle_taken = sim.taken(&sim.start(energy, stars, current_block));

    let mut has_free_benign_card = false;
    let mut has_playable_block_card = false;
    for opt in items(frame, "options") {
        if s(opt, "kind") != "card" || !legal(opt, run, "combat") {
            continue;
        }
        let cost = number(opt, "cost").unwrap_or(-1);
        let star_cost = number(opt, "starCost").unwrap_or(0).max(0);
        if number(opt, "block").unwrap_or(0) > 0 && cost <= energy && star_cost <= stars {
            has_playable_block_card = true;
        }
        let ct = s(opt, "cardType");
        if cost == 0 && star_cost == 0 && opt["costX"] != true && ct != "Curse" && ct != "Status" {
            has_free_benign_card = true;
        }
    }

    let allies_raw = items(frame, "allies");
    let has_is_self = allies_raw.iter().any(|a| a.get("isSelf").is_some());
    let (allies_total, allies_acting) = if has_is_self {
        let others: Vec<_> = allies_raw
            .iter()
            .filter(|a| a["isSelf"] != true && number(a, "hp").unwrap_or(1) > 0)
            .collect();
        (others.len(), others.iter().filter(|a| a["ready"] != true).count())
    } else if allies_raw.len() > 1 {
        let acting = allies_raw
            .iter()
            .filter(|a| a["ready"] != true)
            .count()
            .saturating_sub(1);
        (allies_raw.len() - 1, acting)
    } else {
        (0, 0)
    };

    let mut analysis = TacticalAnalysis {
        incoming_damage,
        current_block,
        unblocked_incoming,
        min_damage_taken: idle_taken,
        max_total_block: current_block,
        next_turn_guaranteed_damage,
        next_turn_max_damage,
        next_turn_no_attack_enemies,
        next_turn_heavy_threat_enemies,
        allies_acting,
        allies_total,
        excluded_cards: sim.excluded.clone(),
        uncertain_effects: !sim.player_known || sim.enemies.iter().any(|e| e.guard.untrusted) || !sim.excluded.is_empty(),
        ..Default::default()
    };

    if !sim.enemies.is_empty() {
        let start = sim.start(energy, stars, current_block);
        let mut search = Search {
            sim: &sim,
            seen: HashMap::new(),
            nodes: 0,
            truncated: false,
            kill_lines: Vec::new(),
            min_taken: sim.taken(&start),
            max_block: current_block,
            max_single: 0,
            killed: vec![false; sim.enemies.len()],
        };
        search.visit(&start, &mut Vec::new());

        analysis.min_damage_taken = search.min_taken;
        analysis.max_total_block = search.max_block;
        analysis.max_single_target_damage = search.max_single;
        analysis.truncated = search.truncated;
        let board_known = sim.player_known && sim.enemies.iter().all(|e| !e.guard.untrusted);
        for (i, e) in sim.enemies.iter().enumerate() {
            if board_known && search.killed[i] {
                analysis.killable_enemies.push(e.id.clone());
            }
        }

        // A HP/potion tradeoff belongs to the turn model. Only a single nondominated cost
        // can take over the HUD automatically.
        if board_known {
            let mut plans: Vec<_> = search.kill_lines.iter().filter_map(|line| {
                lethal_plan(frame, &sim, &start, &line.plays, en).map(|plan| (line.potions, plan))
            }).collect();
            let complete_cost_search = !search.truncated && sim.excluded.is_empty();
            let no_tradeoff = search.kill_lines.first().is_some_and(|line| line.potions == 0 && line.hp_lost == 0);
            if plans.len() == 1 && (complete_cost_search || no_tradeoff) {
                analysis.lethal_plan = plans.pop().map(|(_, plan)| plan);
            } else {
                analysis.lethal_choices = plans;
            }
        }
        analysis.card_previews = sim.card_previews(&start, en);
    }

    analysis.safety_warning = build_safety_warning(
        &analysis,
        hp,
        energy,
        has_playable_block_card,
        has_free_benign_card,
        en,
    );
    analysis
}

/// Turn a simulated kill sequence into plan steps, replaying it to explain what each step does.
fn lethal_plan(
    frame: &Value,
    sim: &Sim,
    start: &Board,
    seq: &[(usize, Option<usize>)],
    en: bool,
) -> Option<CombatPlan> {
    let mut board = start.clone();
    let mut steps = Vec::with_capacity(seq.len());
    for &(ci, target_idx) in seq {
        let card = &sim.cards[ci];
        let next = sim.play(&board, ci, target_idx)?;
        let target_id = target_idx
            .map(|ti| sim.enemies[ti].id.clone())
            .or_else(|| card.fixed_target.clone())
            .unwrap_or_default();
        let label = items(frame, "options")
            .iter()
            .find(|o| key(o) == card.key)
            .map(|o| format_step_label(frame, o, &target_id))
            .unwrap_or_else(|| card.label_base.clone());
        let why = step_reason(sim, &board, &next, card, target_idx, en);
        steps.push(CombatStep {
            key: card.key.clone(),
            target: target_id,
            label,
            why,
        });
        board = next;
    }
    if steps.is_empty() {
        // Depth-0 lethal (e.g. Poison/Doom already kills all primary enemies): end turn immediately.
        let end_opt = items(frame, "options").iter().find(|o| key(o) == "END_TURN");
        let label = end_opt
            .map(|o| name(o).to_owned())
            .unwrap_or_else(|| tr(en, "턴 종료", "End Turn").to_owned());
        steps.push(CombatStep {
            key: "END_TURN".to_owned(),
            target: String::new(),
            label,
            why: tr(
                en,
                "이미 지속 피해로 처치 확정 — 턴 종료",
                "Already lethal from end-of-turn damage — end turn",
            )
            .to_owned(),
        });
    }
    Some(CombatPlan {
        steps,
        next: 0,
        outcome: Some(sim.outcome(&board)),
        alternative: None,
        is_local_lethal: true,
        safety_warning: None,
        briefing: None,
    })
}

/// One short reason for a simulated step: damage dealt, or the setup it provides.
fn step_reason(sim: &Sim, before: &Board, after: &Board, card: &SimCard, target: Option<usize>, en: bool) -> String {
    let dealt = |i: usize| (before.enemies[i].hp + before.enemies[i].block) - (after.enemies[i].hp + after.enemies[i].block);
    let mut parts = Vec::new();
    if let Some(t) = target {
        let d = dealt(t);
        if d > 0 {
            parts.push(tr(
                en,
                &format!("{} 피해 {}", sim.enemies[t].name, d),
                &format!("{d} to {}", sim.enemies[t].name),
            ).to_owned());
        }
    } else if card.aoe {
        let total: i64 = (0..sim.enemies.len()).map(dealt).sum();
        if total > 0 {
            parts.push(tr(en, &format!("전체 피해 {total}"), &format!("AoE {total}")).to_owned());
        }
    }
    for &(effect, _) in &card.effects {
        let text = match effect {
            Effect::EnemyVulnerable => tr(en, "취약 부여", "applies Vulnerable"),
            Effect::EnemyWeak => tr(en, "약화 부여", "applies Weak"),
            Effect::EnemyPoison(_) => tr(en, "독 부여", "applies Poison"),
            Effect::EnemyDoom(_) => tr(en, "파멸 부여", "applies Doom"),
            Effect::SelfStrength(_) => tr(en, "힘 획득", "gains Strength"),
            Effect::SelfDexterity(_) => tr(en, "민첩 획득", "gains Dexterity"),
            Effect::SelfVigor(_) => tr(en, "활력 획득", "gains Vigor"),
            Effect::EnemyStrength(n) if n < 0 => tr(en, "적 힘 감소", "lowers enemy Strength"),
            _ => continue,
        };
        parts.push(text.to_owned());
    }
    if card.self_hp_loss > 0 {
        parts.push(tr(en, &format!("체력 -{}", card.self_hp_loss), &format!("-{} HP", card.self_hp_loss)).to_owned());
    }
    if card.energy_gain > 0 {
        parts.push(tr(en, &format!("에너지 +{}", card.energy_gain), &format!("+{} energy", card.energy_gain)).to_owned());
    }
    parts.join(" · ")
}

/// Per-action changes let a briefing compare the same remaining plays before and after a live update.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PlayImpact {
    hp_saved: i64,
    block_gained: i64,
    energy_used: i64,
    stars_used: i64,
    damage: Vec<(String, i64, bool)>,
}

impl Sim {
    pub(super) fn start_frame(&self, frame: &Value) -> Board {
        let run = &frame["run"];
        self.start(
            number(run, "energy").unwrap_or(0).max(0),
            number(run, "stars").unwrap_or(0).max(0),
            number(run, "block").unwrap_or(0).max(0),
        )
    }

    pub(super) fn play_step(&self, board: &Board, step: &CombatStep) -> Option<Board> {
        let ci = self.cards.iter().position(|c| c.key == step.key)?;
        let card = &self.cards[ci];
        if board.used & (1u32 << ci) != 0 {
            return None;
        }
        let target = if card.targeted {
            Some(
                *card
                    .valid_targets
                    .iter()
                    .find(|&&i| self.enemies[i].id == step.target && board.enemies[i].hp > 0)?,
            )
        } else {
            if card.fixed_target.as_deref().unwrap_or("") != step.target {
                return None;
            }
            None
        };
        self.play(board, ci, target)
    }

    pub(super) fn impact(&self, before: &Board, after: &Board) -> PlayImpact {
        let damage = self
            .enemies
            .iter()
            .zip(before.enemies.iter().zip(&after.enemies))
            .filter_map(|(enemy, (old, new))| {
                let lost = old.hp + old.block - new.hp - new.block;
                (lost != 0).then(|| (enemy.id.clone(), lost, old.hp > 0 && new.hp == 0))
            })
            .collect();
        PlayImpact {
            hp_saved: self.taken(before) - self.taken(after),
            block_gained: after.block - before.block,
            energy_used: before.energy - after.energy,
            stars_used: before.stars - after.stars,
            damage,
        }
    }

    pub(super) fn card_previews(&self, start: &Board, en: bool) -> HashMap<String, String> {
        let mut previews = HashMap::new();
        let before = self.taken(start);
        for (ci, card) in self.cards.iter().enumerate() {
            let targets: Vec<_> = if card.targeted {
                card.valid_targets.iter().copied().map(Some).collect()
            } else {
                vec![None]
            };
            let mut lines = Vec::new();
            for target in targets {
                let Some(next) = self.play(start, ci, target) else {
                    continue;
                };
                let outcome = self.outcome(&next);
                let mut parts = Vec::new();
                let why = step_reason(self, start, &next, card, target, en);
                if !why.is_empty() {
                    parts.push(why);
                }
                if next.block > start.block {
                    parts.push(format!(
                        "{} +{}",
                        tr(en, "방어", "Block"),
                        next.block - start.block
                    ));
                }
                if !outcome.estimated && outcome.expected_kills > 0 {
                    parts.push(format!(
                        "{} {}",
                        tr(en, "처치", "Kills"),
                        outcome.expected_kills
                    ));
                }
                if before != outcome.expected_damage_taken {
                    parts.push(format!(
                        "HP {} {}→{}",
                        tr(en, "손실", "loss"),
                        before,
                        outcome.expected_damage_taken
                    ));
                }
                if !parts.is_empty() {
                    let prefix = if outcome.estimated { "≈ " } else { "" };
                    lines.push(format!("{prefix}{}", parts.join(" · ")));
                }
            }
            if !lines.is_empty() {
                previews.insert(card.key.clone(), lines.join("\n"));
            }
        }
        previews
    }

    pub(super) fn outcome(&self, board: &Board) -> CombatOutcome {
        CombatOutcome {
            estimated: !self.player_known || self.enemies.iter().any(|e| e.guard.untrusted),
            expected_block: board.block,
            expected_damage_taken: self.taken(board),
            expected_kills: board
                .enemies
                .iter()
                .zip(&self.enemies)
                .filter(|(b, e)| b.dies_this_round(e))
                .count(),
            energy_left: board.energy,
        }
    }
}

pub(crate) fn project_steps(
    frame: &Value,
    steps: &[CombatStep],
) -> (Vec<PlayImpact>, Option<CombatOutcome>) {
    let sim = build_sim(frame, 31);
    let mut board = sim.start_frame(frame);
    let mut impacts = Vec::new();
    if sim.enemies.is_empty() {
        return (impacts, None);
    }
    for step in steps.iter().take_while(|s| s.key != "END_TURN") {
        let Some(next) = sim.play_step(&board, step) else {
            return (impacts, None);
        };
        impacts.push(sim.impact(&board, &next));
        board = next;
    }
    let outcome = Some(sim.outcome(&board));
    (impacts, outcome)
}

pub(super) fn simulate_steps(frame: &Value, steps: &[CombatStep]) -> Option<CombatOutcome> {
    project_steps(frame, steps).1
}

pub(super) fn build_safety_warning(
    analysis: &TacticalAnalysis,
    hp: i64,
    energy: i64,
    has_playable_block: bool,
    has_free_benign: bool,
    en: bool,
) -> Option<String> {
    if analysis.lethal_plan.is_some() || !analysis.lethal_choices.is_empty() {
        return None;
    }
    if analysis.unblocked_incoming > 0 && analysis.min_damage_taken < analysis.unblocked_incoming {
        let saved = analysis.unblocked_incoming - analysis.min_damage_taken;
        // A budget-limited search may have missed better lines, so its figures are marked as estimates.
        let approx = if analysis.truncated || analysis.uncertain_effects { "≈" } else { "" };
        return Some(if en {
            format!(
                "Incoming {} unblocked — can reduce by {approx}{} (min taken {approx}{})",
                analysis.unblocked_incoming, saved, analysis.min_damage_taken
            )
        } else {
            format!(
                "예고 피해 {} 무방비 — 최대 {approx}{} 경감 가능 (최소 피격 {approx}{})",
                analysis.unblocked_incoming, saved, analysis.min_damage_taken
            )
        });
    }
    if analysis.unblocked_incoming > 0 && has_playable_block {
        return Some(
            tr(
                en,
                "남은 에너지로 방어 카드를 낼 수 있습니다",
                "Playable block card still available",
            )
            .to_owned(),
        );
    }
    if energy == 0 && has_free_benign {
        return Some(
            tr(
                en,
                "0코스트 사용 가능 카드가 손에 남아 있습니다",
                "Playable 0-cost card still in hand",
            )
            .to_owned(),
        );
    }
    if analysis.next_turn_guaranteed_damage >= 20
        || (analysis.next_turn_guaranteed_damage >= 12
            && analysis.next_turn_guaranteed_damage * 3 >= hp)
    {
        return Some(if en {
            format!(
                "Next turn guaranteed {} dmg — consider killing or prepping defense",
                analysis.next_turn_guaranteed_damage
            )
        } else {
            format!(
                "다음 턴 확정 피해 {} 예고 — 사전 처치 또는 방어 준비 고려",
                analysis.next_turn_guaranteed_damage
            )
        });
    }
    None
}

pub fn is_dangerous_turn(frame: &Value, analysis: &TacticalAnalysis) -> bool {
    if !analysis.lethal_choices.is_empty() { return true; }
    let run = &frame["run"];
    let room = s(run, "roomType").to_ascii_lowercase();
    // Elite and boss fights get an opening briefing and one whenever damage or a heavy blow is coming,
    // not a paid call on every quiet turn.
    if (room.contains("boss") || room.contains("elite"))
        && (number(run, "turn").is_none_or(|t| t <= 1)
            || analysis.unblocked_incoming > 0
            || !analysis.next_turn_heavy_threat_enemies.is_empty())
    {
        return true;
    }
    let hp = number(run, "hp").unwrap_or(50).max(1);
    if analysis.next_turn_guaranteed_damage >= hp || analysis.next_turn_guaranteed_damage >= 20 {
        return true;
    }
    if analysis.unblocked_incoming <= 0 {
        return false;
    }
    // Dangerous if unblocked incoming is lethal or >= 20% of current HP or >= 15 damage
    analysis.unblocked_incoming >= hp
        || analysis.unblocked_incoming * 5 >= hp
        || analysis.unblocked_incoming >= 15
}

// ---------------------------------------------------------------------------
// Step-by-step Tracking with Copy-Equivalence Matching
// ---------------------------------------------------------------------------
