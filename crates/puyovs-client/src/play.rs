//! Playing a Match in the client: the Match the arena shows
//! ([`ArenaMatch`]), and the offline game that drives it ([`OfflineGame`]).
//!
//! Every Match ticks in `FixedUpdate` on a 16 ms timestep (ADR 0004). The
//! arena draws the Tick just played ([`ArenaMatch::current`]) on every
//! frame until the next one, as Legacy draws right after each Tick. Offline play keeps Bevy's default cap on catch-up (the virtual
//! clock's 250 ms maximum delta); an online Match (#57) lifts it.
//!
//! The driver decides what goes into each Tick: here [`OfflineGame`] holds
//! the sampled Buttons on the player's Local Seat, gives up a solo game on
//! Start, and pauses; each CPU ([`Cpu`]) holds its own Buttons on its Local
//! Seat in the same [`TickInput`]. A Room (#57) feeds Remote Seats'
//! messages instead.
//!
//! Before an offline game, character select runs in the arena
//! ([`CharacterSelect`], [`OfflineView::Select`]), one Tick at a time on
//! the same timestep.

use crate::charselect::{CharacterSelect, SelectOutcome};
use crate::controls::{ButtonSampler, menu_buttons};
use crate::cpu::Cpu;
use crate::effects::SeatEffects;
use crate::end_menu::{self, EndChoice, EndMenu};
use crate::session::Section;
use crate::settings::Settings;
use crate::show::{Light, Lights, SeatShow, SeatTrays, TrayBounces};
use bevy::prelude::*;
use puyovs_core::game::{
    Buttons, Event, Match, MatchSetup, RoomOptions, RuleSetKind, SeatSetup, TICK, TickInput,
    TickOutput,
};

/// Something the arena animates, from one Tick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cue {
    /// One of the Match's presentation events.
    Event(Event),
    /// A puyo came to rest at `(x, y)`: it and those under it bounce.
    Landed { seat: usize, x: i32, y: i32 },
}

/// The Match on screen, and what happened since the arena last looked.
#[derive(Resource, Debug, Clone)]
pub struct ArenaMatch {
    current: Match,
    /// Each cue with the Tick it happened on (the Tick count after it).
    cues: Vec<(u32, Cue)>,
    /// Each Seat's presentation after the current Tick.
    shows: Vec<SeatShow>,
    effects: Vec<SeatEffects>,
    lights: Lights,
    trays: TrayBounces,
}

impl ArenaMatch {
    pub fn new(m: Match) -> Self {
        let shows: Vec<SeatShow> = (0..m.view().seat_count())
            .map(|seat| SeatShow::new(&m.view().seat(seat), seat, m.view().rule_set()))
            .collect();
        let effects = (0..m.view().seat_count())
            .map(|seat| SeatEffects::new(&m.view().seat(seat), seat))
            .collect();
        Self {
            current: m,
            cues: Vec::new(),
            effects,
            trays: TrayBounces::new(shows.len()),
            shows,
            lights: Lights::default(),
        }
    }

    /// What the arena shows of Seat `seat` beyond the Match's state, after
    /// the current Tick.
    pub fn show(&self, seat: usize) -> &SeatShow {
        &self.shows[seat]
    }

    /// Seat `seat`'s pops, particles and chain word after the current Tick.
    pub fn effects(&self, seat: usize) -> &SeatEffects {
        &self.effects[seat]
    }

    /// Seat `seat`'s garbage trays' bounce after the current Tick.
    pub fn trays(&self, seat: usize) -> SeatTrays {
        self.trays.seat(seat)
    }

    /// The attack and defence lights after the current Tick.
    pub fn lights(&self) -> &[Light] {
        self.lights.all()
    }

    pub fn current(&self) -> &Match {
        &self.current
    }

    /// Plays one Tick, keeping the cues it makes.
    pub fn tick(&mut self, input: TickInput) -> TickOutput {
        let previous = self.current.clone();
        let out = self.current.tick(input);
        let tick = self.current.view().tick();
        for seat in 0..self.current.view().seat_count() {
            for (x, y) in landings(&previous, &self.current, seat) {
                self.cues.push((tick, Cue::Landed { seat, x, y }));
            }
        }
        for event in &out.events {
            if !matches!(event, Event::Diagnostic(_)) {
                self.cues.push((tick, Cue::Event(event.clone())));
            }
        }
        let (before, after) = (previous.view(), self.current.view());
        self.lights.step(&after, &out.events);
        self.trays.step(&before, &after, &out.events, tick);
        for (seat, (show, effects)) in self.shows.iter_mut().zip(&mut self.effects).enumerate() {
            let events: Vec<&Event> = out
                .events
                .iter()
                .filter(|e| event_seat(e) == Some(seat))
                .collect();
            show.step(&before.seat(seat), &after.seat(seat), &events, tick);
            effects.step(&before.seat(seat), &after.seat(seat), &events);
        }
        out
    }

    /// The cues since the last call.
    pub fn take_cues(&mut self) -> Vec<(u32, Cue)> {
        std::mem::take(&mut self.cues)
    }
}

/// The Seat an event is about.
fn event_seat(event: &Event) -> Option<usize> {
    match event {
        Event::Popped { seat, .. }
        | Event::AttackSent { seat, .. }
        | Event::Defended { seat, .. }
        | Event::CounterAttack { seat, .. }
        | Event::GarbageDropped { seat, .. }
        | Event::AllClear { seat }
        | Event::FeverStarted { seat }
        | Event::FeverEnded { seat }
        | Event::Lost { seat } => Some(*seat),
        Event::Diagnostic(_) => None,
    }
}

/// Cells of `seat` where a puyo came to rest this Tick.
fn landings(before: &Match, after: &Match, seat: usize) -> Vec<(i32, i32)> {
    let (b, a) = (before.view().seat(seat), after.view().seat(seat));
    let mut out = Vec::new();
    for x in 0..puyovs_core::game::BOARD_WIDTH as i32 {
        // The hidden rows too: a puyo landing there bounces those under it.
        for y in 0..puyovs_core::game::BOARD_HEIGHT as i32 {
            let Some(now) = a.cell(x, y) else { continue };
            let was_falling = match b.cell(x, y) {
                None => true,
                Some(p) => p.rise > 0 || p.kind != now.kind,
            };
            if now.rise == 0 && was_falling {
                out.push((x, y));
            }
        }
    }
    out
}

/// The offline Rule Sets the setup offers, in the reference prototype's
/// order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OfflineRules {
    #[default]
    Tsu,
    Fever,
    Endless,
    EndlessFever,
    NonStopFever,
}

impl OfflineRules {
    pub const ALL: [OfflineRules; 5] = [
        OfflineRules::Tsu,
        OfflineRules::Fever,
        OfflineRules::Endless,
        OfflineRules::EndlessFever,
        OfflineRules::NonStopFever,
    ];

    pub fn kind(self) -> RuleSetKind {
        match self {
            OfflineRules::Tsu => RuleSetKind::OfflineTsu,
            OfflineRules::Fever => RuleSetKind::OfflineFever,
            OfflineRules::Endless => RuleSetKind::Endless,
            OfflineRules::EndlessFever => RuleSetKind::EndlessFever,
            OfflineRules::NonStopFever => RuleSetKind::NonStopFever,
        }
    }

    /// The UI string naming it.
    pub fn label(self) -> &'static str {
        match self {
            OfflineRules::Tsu => "rules-tsu",
            OfflineRules::Fever => "rules-fever",
            OfflineRules::Endless => "rules-endless",
            OfflineRules::EndlessFever => "rules-endless-fever",
            OfflineRules::NonStopFever => "rules-non-stop-fever",
        }
    }

    /// The target point Legacy's offline setup gives it
    /// (`RuleSetInfo::setRules`): 120 for Fever, 70 for the others.
    pub fn target_point(self) -> i32 {
        match self {
            OfflineRules::Fever => 120,
            _ => 70,
        }
    }
}

/// What the offline setup chose.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfflineSetup {
    pub rules: OfflineRules,
    /// Seats, 1-8: the player's, then a CPU in each of the others.
    pub players: u8,
    /// Colours in play, 3-5.
    pub colors: u8,
}

/// The most Seats an offline game has.
pub const MAX_PLAYERS: u8 = 8;

impl Default for OfflineSetup {
    fn default() -> Self {
        Self {
            rules: OfflineRules::Tsu,
            players: 2,
            colors: 4,
        }
    }
}

impl OfflineSetup {
    /// The Match this setup plays, with `seed`: a Local Seat for each of
    /// `characters` (Character Slots), the player's first.
    pub fn match_setup(&self, seed: u32, characters: &[u8]) -> MatchSetup {
        MatchSetup {
            rule_set: self.rules.kind(),
            options: RoomOptions {
                target_point: self.rules.target_point(),
                ..RoomOptions::default()
            },
            seed,
            seats: characters
                .iter()
                .map(|&character| SeatSetup {
                    character,
                    colors: self.colors,
                    ..SeatSetup::local()
                })
                .collect(),
        }
    }
}

/// The characters picked last time, where the cursors start next time.
#[derive(Resource, Debug, Clone, Default, PartialEq, Eq)]
pub struct LastPicks(pub Vec<u8>);

/// An offline game: the player on Seat 0, a CPU on each other Seat.
#[derive(Resource, Debug, Clone)]
pub struct OfflineGame {
    pub setup: OfflineSetup,
    pub paused: bool,
    /// The Tick the player's Seat lost or won on.
    pub over_at: Option<u32>,
    /// The Tick on which no Seat was playing any more.
    pub settled_at: Option<u32>,
    /// Legacy's in-field end-of-match menu, once open.
    pub end_menu: Option<EndMenu>,
    /// Each Seat's Character Slot.
    characters: Vec<u8>,
    /// The CPUs of Seats 1 and up.
    cpus: Vec<Cpu>,
    /// The Buttons of the last Tick, to see fresh presses.
    last: Buttons,
}

impl OfflineGame {
    /// A game of `setup` with these characters; `seed` also seeds the CPUs'
    /// random moves.
    pub fn new(setup: OfflineSetup, characters: Vec<u8>, seed: u32) -> Self {
        let options = setup.match_setup(seed, &characters).options;
        let cpus = (1..characters.len())
            .map(|seat| Cpu::new(u64::from(seed) << 8 | seat as u64, &options))
            .collect();
        Self {
            setup,
            paused: false,
            over_at: None,
            settled_at: None,
            end_menu: None,
            characters,
            cpus,
            last: Buttons::NONE,
        }
    }

    /// Each Seat's Character Slot, the player's first.
    pub fn characters(&self) -> &[u8] {
        &self.characters
    }

    /// A game alone: Start gives it up, as Legacy's solo "endless mode"
    /// does for any Rule Set (`Game::playGame`).
    pub fn solo(&self) -> bool {
        self.characters.len() == 1
    }

    pub fn is_over(&self) -> bool {
        self.over_at.is_some()
    }
}

/// Where the Offline section is: the setup form, character select in the
/// arena, or a game in the arena.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(Section = Section::Offline)]
pub enum OfflineView {
    #[default]
    Setup,
    Select,
    Game,
}

/// What the player asks of an offline game.
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineRequest {
    /// From the setup form to character select.
    ChooseCharacters,
    /// Take back the last pick, or with none, go back to the setup form.
    Undo,
    /// Pick this Character Slot for whoever is choosing (a click on the
    /// grid).
    Pick(u8),
    /// Start a game with the characters picked, or once a game is over
    /// (Rematch on the end menu), play it again with the same ones.
    Play,
    /// Pause, or resume.
    TogglePause,
    /// Leave the game for the setup form.
    Quit,
}

/// A seed for a new offline game: there is no peer to agree with, so any
/// value will do.
fn fresh_seed() -> u32 {
    use std::hash::{BuildHasher, RandomState};
    (RandomState::new().hash_one(std::time::SystemTime::now()) % 1_000_000) as u32
}

fn start_game(
    setup: OfflineSetup,
    characters: Vec<u8>,
    commands: &mut Commands,
    sampler: &mut ButtonSampler,
    next: &mut NextState<OfflineView>,
) {
    let seed = fresh_seed();
    commands.insert_resource(ArenaMatch::new(Match::new(
        setup.match_setup(seed, &characters),
    )));
    commands.insert_resource(LastPicks(characters.clone()));
    commands.insert_resource(OfflineGame::new(setup, characters, seed));
    commands.remove_resource::<CharacterSelect>();
    // Whatever started the game (Enter on Play, Start) must not also play.
    sampler.release_all();
    next.set(OfflineView::Game);
}

#[allow(clippy::too_many_arguments)]
fn handle_requests(
    mut requests: MessageReader<OfflineRequest>,
    setup: Res<OfflineSetup>,
    last_picks: Res<LastPicks>,
    game: Option<ResMut<OfflineGame>>,
    select: Option<ResMut<CharacterSelect>>,
    mut sampler: ResMut<ButtonSampler>,
    mut next: ResMut<NextState<OfflineView>>,
    mut commands: Commands,
) {
    let (mut game, mut select) = (game, select);
    for request in requests.read() {
        match request {
            OfflineRequest::ChooseCharacters => {
                // From the end menu, the game is over and done with.
                commands.remove_resource::<OfflineGame>();
                commands.remove_resource::<ArenaMatch>();
                commands.insert_resource(CharacterSelect::new(
                    usize::from(setup.players.clamp(1, MAX_PLAYERS)),
                    &last_picks.0,
                ));
                sampler.release_all();
                next.set(OfflineView::Select);
            }
            OfflineRequest::Undo => {
                if let Some(select) = select.as_deref_mut()
                    && !select.undo()
                {
                    commands.remove_resource::<CharacterSelect>();
                    next.set(OfflineView::Setup);
                }
            }
            OfflineRequest::Pick(slot) => {
                if let Some(select) = select.as_deref_mut() {
                    select.pick(*slot);
                }
            }
            OfflineRequest::Play => {
                let characters = match (select.as_deref(), game.as_deref()) {
                    (Some(select), _) => select.picks(),
                    (None, Some(game)) if game.is_over() => Some(game.characters.clone()),
                    _ => None,
                };
                if let Some(characters) = characters {
                    // A new game takes the form's choices; playing again,
                    // the last game's.
                    let setup = match (&select, game.as_deref()) {
                        (None, Some(game)) => game.setup,
                        _ => *setup,
                    };
                    start_game(setup, characters, &mut commands, &mut sampler, &mut next);
                }
            }
            OfflineRequest::TogglePause => {
                if let Some(game) = game.as_deref_mut()
                    && !game.is_over()
                {
                    game.paused = !game.paused;
                    sampler.release_all();
                }
            }
            OfflineRequest::Quit => {
                commands.remove_resource::<OfflineGame>();
                commands.remove_resource::<ArenaMatch>();
                commands.remove_resource::<CharacterSelect>();
                next.set(OfflineView::Setup);
            }
        }
    }
}

/// Esc, or a pad's Select, pauses and resumes: fixed keys, never Bindings.
fn pause_keys(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<&Gamepad>,
    mut requests: MessageWriter<OfflineRequest>,
) {
    if keys.just_pressed(KeyCode::Escape)
        || pads.iter().any(|p| p.just_pressed(GamepadButton::Select))
    {
        requests.write(OfflineRequest::TogglePause);
    }
}

/// While paused, B quits to the setup form, so a gamepad alone can leave
/// a game.
fn quit_paused(
    game: Res<OfflineGame>,
    mut sampler: ResMut<ButtonSampler>,
    mut last: Local<Buttons>,
    settings: Res<Settings>,
    mut requests: MessageWriter<OfflineRequest>,
) {
    if !game.paused {
        *last = Buttons::NONE;
        return;
    }
    let held = menu_buttons(sampler.sample(), settings.swap_confirm_cancel);
    if held.without(*last).contains(Buttons::B) {
        requests.write(OfflineRequest::Quit);
    }
    *last = held;
}

/// One Tick of the offline game.
fn tick_offline(
    mut game: ResMut<OfflineGame>,
    mut arena: ResMut<ArenaMatch>,
    mut sampler: ResMut<ButtonSampler>,
    settings: Res<Settings>,
    mut requests: MessageWriter<OfflineRequest>,
) {
    if game.paused {
        return;
    }
    let buttons = sampler.sample();
    let fresh = buttons.without(game.last);
    game.last = buttons;
    let mut input = TickInput::new().hold(0, buttons);
    for (i, cpu) in game.cpus.iter_mut().enumerate() {
        let seat = i + 1;
        input = input.hold(seat, cpu.buttons(arena.current().view().seat(seat)));
    }
    // Legacy plays the menu before the players (`Game::playGame`).
    if let Some(menu) = game.end_menu.as_mut()
        && let Some(choice) = menu.tick(menu_buttons(fresh, settings.swap_confirm_cancel))
    {
        requests.write(match choice {
            EndChoice::Rematch => OfflineRequest::Play,
            EndChoice::SelectCharacter => OfflineRequest::ChooseCharacters,
            EndChoice::Quit => OfflineRequest::Quit,
        });
    }
    let seat_lost = arena.current().view().seat(0).lost();
    if game.solo() && buttons.contains(Buttons::START) && !seat_lost {
        input = input.give_up(0);
    }
    arena.tick(input);
    let view = arena.current().view();
    let tick = view.tick();
    let player = view.seat(0);
    if game.over_at.is_none() && (player.lost() || player.won()) {
        game.over_at = Some(tick);
    }
    let playing = (0..view.seat_count()).any(|i| {
        let seat = view.seat(i);
        !seat.lost() && !seat.won()
    });
    if game.settled_at.is_none() && !playing {
        game.settled_at = Some(tick);
    }
    if let Some(settled) = game.settled_at
        && game.end_menu.is_none()
        && end_menu::opens(settled, tick)
    {
        game.end_menu = Some(EndMenu::default());
        // `Game::checkEnd` releases everyone's Buttons as the menu opens.
        sampler.release_all();
        game.last = Buttons::NONE;
    }
}

/// One Tick of character select, from the player's Buttons.
fn tick_select(
    select: Option<ResMut<CharacterSelect>>,
    mut sampler: ResMut<ButtonSampler>,
    settings: Res<Settings>,
    mut requests: MessageWriter<OfflineRequest>,
) {
    let Some(mut select) = select else { return };
    match select.tick(menu_buttons(sampler.sample(), settings.swap_confirm_cancel)) {
        SelectOutcome::Choosing => {}
        SelectOutcome::Back => {
            requests.write(OfflineRequest::Undo);
        }
        SelectOutcome::Play => {
            requests.write(OfflineRequest::Play);
        }
    }
}

/// Leaving the Offline section pauses a running game; coming back shows it.
fn pause_on_leave(game: Option<ResMut<OfflineGame>>) {
    if let Some(mut game) = game
        && !game.is_over()
    {
        game.paused = true;
    }
}

fn resume_view(
    game: Option<Res<OfflineGame>>,
    select: Option<Res<CharacterSelect>>,
    mut next: ResMut<NextState<OfflineView>>,
) {
    if game.is_some() {
        next.set(OfflineView::Game);
    } else if select.is_some() {
        next.set(OfflineView::Select);
    }
}

pub(crate) struct PlayPlugin;

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_duration(TICK))
            .add_sub_state::<OfflineView>()
            .init_resource::<OfflineSetup>()
            .init_resource::<LastPicks>()
            .add_message::<OfflineRequest>()
            .add_systems(OnEnter(Section::Offline), resume_view)
            .add_systems(OnExit(Section::Offline), pause_on_leave)
            .add_systems(
                Update,
                (
                    (
                        pause_keys,
                        quit_paused.run_if(resource_exists::<OfflineGame>),
                    )
                        .run_if(in_state(OfflineView::Game)),
                    handle_requests,
                )
                    .chain(),
            )
            .add_systems(
                FixedUpdate,
                (
                    tick_offline
                        .run_if(in_state(OfflineView::Game))
                        .run_if(resource_exists::<OfflineGame>)
                        .run_if(resource_exists::<ArenaMatch>),
                    tick_select
                        .run_if(in_state(OfflineView::Select))
                        .run_if(resource_exists::<CharacterSelect>),
                ),
            );
    }
}
