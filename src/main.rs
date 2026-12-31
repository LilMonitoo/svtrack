mod https;
mod websocket;
mod readfile;
mod model;
mod link;
mod settings;

use std::{collections::HashMap, time::Duration};

use base64::engine::{general_purpose, Engine};
use readfile::{read_lockfile, read_shooter_log};
use settings::{Settings, TrackerPref, TeamLayoutPref};
use iced::{Background, Color, ContentFit, Element, Font, Length, Subscription, Task, color, font, window,
    alignment::{Horizontal, Vertical}, 
    widget::{Container, Image, Row, button, column, container, image, row, rule, scrollable, text}};
use serde::de::DeserializeOwned;

use crate::model::*;

fn main() -> iced::Result {
    let logo: Option<window::Icon> = window::icon::from_file_data(include_bytes!(
        concat!(env!("CARGO_MANIFEST_DIR"), "/images/svtrack_logo.png")
    ), None).ok();
    
    iced::application(Svtrack::boot, Svtrack::update, Svtrack::view)
        .window(window::Settings {
            icon: logo,
            ..Default::default()
        })
        .title(Svtrack::title)
        .theme(Svtrack::theme) 
        .centered()
        .subscription(Svtrack::subscription)
        .run()
}

struct Svtrack {
    screen: Screen,
    lockfile: bool,
    pending: Option<Pending>,
    // local
    agents_map: HashMap<String, (String, Option<String>)>, // k=uuid, v=(displayName, displayIconURL)
    rank_map: HashMap<u64, (String, Option<String>)>, // k=uuid, v=(tier_name, displayIconURL)
    icon_cache: HashMap<String, image::Handle>, // k=displayIconURL, v = image handle
    port: u32,
    password: String,
    player_name: String,
    player_tag: String,
    // remote var
    puuid: String,
    region: String,
    shard: String,
    auth_token: String,
    entitlement_token: String,
    version: String,
    // match info (glz)
    match_completed: bool,
    pregame_match_id: Option<String>,
    last_event: Option<MessageData>,
    is_ranked: bool,
    ally_players: Vec<PregamePlayer>,
    // k=puuid, v=(name, tag, agent uuid, peak_rank, current_rr, party_id, win/loss record)
    ally_info: HashMap<String, (String, String, String, u64, u16, String, Vec<i8>)>, 
    enemy_players: Vec<PregamePlayer>,
    // // k=puuid, v=(name, tag, agent uuid, peak_rank, current_rr, party_id, win/loss record)
    enemy_info: HashMap<String, (String, String, String, u64, u16, String, Vec<i8>)>, 
    party_map: HashMap<String, u8>,
    settings: Settings,
}

#[derive(Debug, Clone)]
pub enum Message {
    Agents(AgentsResponse),
    Ranks(RankData),
    ImageLoaded(String, image::Handle),
    SetPlayer(Result<(u16, MainPlayerData), String>),
    SetToken(Result<(u16, Tokens), String>),
    WsEvent(MessagingEvent),
    LockfileFound(u32, String),
    ClientLost,
    PregameDone(Result<(u16, PregameData), String>),
    ResolveAllyDone(Result<(u16, Vec<PlayerNameEntry>), String>),
    ResolveEnemyDone(Result<(u16, Vec<PlayerNameEntry>), String>),
    ResolveAllyPlayerRRHistoryDone(Result<(u16, CompUpdatesResponse, String), String>),
    ResolveEnemyPlayerRRHistoryDone(Result<(u16, CompUpdatesResponse, String), String>),
    ResolveAllyPlayerWinLossDone(Result<(u16, MatchDetailsResponse, String), String>, String, bool, usize),
    ResolveEnemyPlayerWinLossDone(Result<(u16, MatchDetailsResponse, String), String>, String, bool, usize),
    ResolveAllyPeakRankDone(Result<(u16, PlayerMMRResponse, String), String>),
    ResolveEnemyPeakRankDone(Result<(u16, PlayerMMRResponse, String), String>),
    MatchDetailsDone(Result<(u16, MatchDetailsResponse, String), String>),
    OpenTracker(String),
    OpenTrackerDone(Result<(), String>),
    Settings(settings::Message),
    OpenSettings,
    ReturnMainScreen,
}

enum Pending {
    Pregame(String),
    Names(bool), // true = ally, false = enemy
    History(String, bool), // true = ally, false = enemy
    WinLoss(String, String, bool, usize),
    Peak(String, bool), // true = ally, false = enemy
    MatchDetails(String),
}

impl Svtrack {
    fn boot() -> (Self, Task<Message>) {
        let mut tasks = Vec::new();

        let (lockfile, port, password) = match read_lockfile() {
            Ok((p, pw)) => (true, p, pw),
            Err(_) => (false, 0, String::new()),
        };
        
        let (region, shard, version) = match read_shooter_log() {
            Ok((r, s, v)) => (r, s, v),
            Err(_) => (String::new(), String::new(), String::new()),
        };

        let agent_path = "/agents?isPlayableCharacter=true";
        let agent_task = Task::perform(get_agents(agent_path.to_string()), Message::Agents);

        let comp_path = "/competitivetiers/03621f52-342b-cf4e-4f86-9350a49c6d04";
        let comp_task = Task::perform(get_ranks(comp_path.to_string()), Message::Ranks);

        tasks.push(agent_task);
        tasks.push(comp_task);

        (
            Svtrack {
                screen: Screen::default(),
                lockfile,
                pending: None,
                agents_map: HashMap::new(),
                rank_map: HashMap::new(),
                icon_cache: HashMap::new(),
                port,
                password,
                player_name: String::new(),
                player_tag: String::new(),
                puuid: String::new(),
                region,
                shard,
                auth_token: String::new(),
                entitlement_token: String::new(),
                version,
                match_completed: true,
                pregame_match_id: None,
                last_event: None,
                is_ranked: false,
                ally_players: Vec::new(),
                ally_info: HashMap::new(),
                enemy_players: Vec::new(),
                enemy_info: HashMap::new(),
                party_map: HashMap::new(),
                settings: Settings::load(),
            },
            Task::batch(tasks),
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::run_with((), |_| {
            iced::stream::channel(100, |output| websocket::connect(output))
        })
    }

    fn title(&self) -> String {
        String::from(self.screen.title())
    }

    fn theme(&self) -> Option<iced::Theme> {
        self.settings.theme()
    }

    fn refresh_and_retry(&mut self, pending: Pending) -> Task<Message> {
        self.pending = Some(pending);
        Task::perform(token_json(self.port, basic_encode(&self.password)), Message::SetToken)
    }

    fn retry_pending(&mut self) -> Task<Message> {
        match self.pending.take() {
            Some(Pending::Pregame(id)) => {
                let path = format!("/pregame/v1/matches/{}", id);
                Task::perform(pregame_json(self.region.clone(), self.shard.clone(), path, 
                        self.auth_token.clone(), self.entitlement_token.clone(), self.version.clone()), 
                    Message::PregameDone)
            }
            Some(Pending::Names(is_ally)) => {
                let mut subject_ids = Vec::new();
                if is_ally {
                    for player in &self.ally_players {
                        if !self.match_completed {
                            if !player.player_identity.incognito {
                                subject_ids.push(player.subject.clone());
                            }
                        } else {
                            if player.player_identity.incognito {
                                subject_ids.push(player.subject.clone());
                            }
                        }
                    }
                } else {
                    for player in &self.enemy_players {
                        if !self.match_completed {
                            if !player.player_identity.incognito {
                                subject_ids.push(player.subject.clone());
                            }
                        } else {
                            if player.player_identity.incognito {
                                subject_ids.push(player.subject.clone());
                            }
                        }
                    }
                }

                Task::perform(resolve_names(self.match_completed, self.shard.clone(), subject_ids, 
                        self.auth_token.clone(), self.entitlement_token.clone(), self.version.clone()), 
                    if is_ally { Message::ResolveAllyDone } else { Message:: ResolveEnemyDone })
            }
            Some(Pending::History(puuid, is_ally)) => {
                Task::perform(rr_history(self.shard.clone(), puuid, self.auth_token.clone(), 
                        self.entitlement_token.clone(), self.version.clone()), 
                    if is_ally { Message::ResolveAllyPlayerRRHistoryDone } else { Message::ResolveEnemyPlayerRRHistoryDone })
            }
            Some(Pending::WinLoss(puuid, match_id, is_ally, index)) => {
                Task::perform(get_match_details(self.shard.clone(), match_id, self.auth_token.clone(), 
                        self.entitlement_token.clone(), self.version.clone()), move |result| {
                    if is_ally { Message::ResolveAllyPlayerWinLossDone(result, puuid, true, index) }
                    else { Message::ResolveEnemyPlayerWinLossDone(result, puuid, false, index) }
                })
            }
            Some(Pending::Peak(puuid, is_ally)) => {
                Task::perform(get_player_mmr(self.shard.clone(), puuid, self.auth_token.clone(), 
                        self.entitlement_token.clone(), self.version.clone()), 
                    if is_ally { Message::ResolveAllyPeakRankDone } else { Message::ResolveEnemyPeakRankDone })
            }
            Some(Pending::MatchDetails(id)) => {
                Task::perform(get_match_details(self.shard.clone(), id, self.auth_token.clone(), 
                        self.entitlement_token.clone(), self.version.clone()), 
                    Message::MatchDetailsDone)
            }
            None => Task::none(),
        }
    }

    fn match_data_loaded(&mut self, pregamedata: PregameData) -> Task<Message> {
        self.is_ranked = pregamedata.is_ranked;
        
        let mut tasks = Vec::new();

        let mut ally_names_task = Task::none();
        if let Some(ally_team) = pregamedata.ally_team {
            // resolve ally names
            let mut subject_ids = Vec::new();
            for player in &ally_team.players {
                if let Some(value) = self.ally_info.get_mut(&player.subject) {
                    value.2 = player.character_id.clone();
                }
                if let Some(agent) = self.agents_map.get(&player.character_id) {
                    if let Some(icon_task) = icon_task(&agent.1, &self.icon_cache) {
                        tasks.push(icon_task);
                    }
                }
                if !player.player_identity.incognito {
                    subject_ids.push(player.subject.clone());
                }
            }
            if self.ally_info.is_empty() {
                ally_names_task = Task::perform(resolve_names(self.match_completed, self.shard.clone(), subject_ids, self.auth_token.clone(), self.entitlement_token.clone(), 
                        self.version.clone()), Message::ResolveAllyDone);
                tasks.push(ally_names_task);
            } else {
                tasks.push(ally_names_task);
            }
            self.ally_players = ally_team.players;
        }

        let mut enemy_names_task = Task::none();
        if let Some(enemy_team) = pregamedata.enemy_team {
            // resolve enemy names
            let mut subject_ids = Vec::new();
            for player in &enemy_team.players {
                if let Some(agent) = self.agents_map.get(&player.character_id) {
                    if let Some(icon_task) = icon_task(&agent.1, &self.icon_cache) {
                        tasks.push(icon_task);
                    }
                }
                if !self.enemy_info.is_empty() {
                    if let Some(value) = self.enemy_info.get_mut(&player.subject) {
                        value.2 = player.character_id.clone();
                    }
                }
                if !player.player_identity.incognito {
                    subject_ids.push(player.subject.clone());
                }
            }
            if self.enemy_info.is_empty() {
                enemy_names_task = Task::perform(resolve_names(self.match_completed, self.shard.clone(), subject_ids, self.auth_token.clone(), self.entitlement_token.clone(), 
                        self.version.clone()), Message::ResolveEnemyDone);
                tasks.push(enemy_names_task);
            } else {
                tasks.push(enemy_names_task);
            }
            self.enemy_players = enemy_team.players;
        }

        Task::batch(tasks)
    }

    fn resolve_ally(&mut self, names: Vec<PlayerNameEntry>) -> Task<Message> {
        for name in &names {
            if !self.match_completed {
                self.ally_info.insert(name.subject.clone(), (name.game_name.clone(), name.tag_line.clone(), "".to_string(),
                0, 0, "".to_string(), vec![0, 0, 0, 0, 0]));
            } else {
                if let Some(ally) = self.ally_info.get_mut(&name.subject) {
                    ally.0 = name.game_name.clone();
                    ally.1 = name.tag_line.clone();
                }
            }
        }

        if !self.match_completed {
            let mut tasks = Vec::new();
            for player in &self.ally_players {
                if !self.ally_info.contains_key(&player.subject) {
                    self.ally_info.insert(player.subject.clone(), ("".to_string(), "".to_string(), player.character_id.clone(),
                    0, 0, "".to_string(), vec![0, 0, 0, 0, 0]));
                }
                if self.is_ranked {
                    // get current rr
                    let rr_task = Task::perform(rr_history(self.shard.clone(), player.subject.clone(), self.auth_token.clone(), self.entitlement_token.clone(), 
                            self.version.clone()), Message::ResolveAllyPlayerRRHistoryDone);
                    tasks.push(rr_task);

                    // get peak rank
                    let player_mmr_task = Task::perform(get_player_mmr(self.shard.clone(), player.subject.clone(), self.auth_token.clone(), 
                            self.entitlement_token.clone(), self.version.clone()), Message::ResolveAllyPeakRankDone);
                    tasks.push(player_mmr_task);
                }
            }
            Task::batch(tasks)
        } else {
            Task::none()
        }
    }

    fn resolve_enemy(&mut self, names: Vec<PlayerNameEntry>) -> Task<Message> {
        for name in &names {
            if !self.match_completed {
                self.enemy_info.insert(name.subject.clone(), (name.game_name.clone(), name.tag_line.clone(), "".to_string(),
                0, 0, "".to_string(), vec![0, 0, 0, 0, 0]));
            } else {
                if let Some(enemy) = self.enemy_info.get_mut(&name.subject) {
                    enemy.0 = name.game_name.clone();
                    enemy.1 = name.tag_line.clone();
                }
            }
        }

        if !self.match_completed {
            let mut tasks = Vec::new();
            for player in &self.enemy_players {
                if !self.enemy_info.contains_key(&player.subject) {
                    self.enemy_info.insert(player.subject.clone(), ("".to_string(), "".to_string(), player.character_id.clone(),
                    0, 0, "".to_string(), vec![0, 0, 0, 0, 0]));
                }
                if self.is_ranked {
                    let rr_task = Task::perform(rr_history(self.shard.clone(), player.subject.clone(), self.auth_token.clone(), self.entitlement_token.clone(), 
                            self.version.clone()), Message::ResolveEnemyPlayerRRHistoryDone);
                    tasks.push(rr_task);

                    let player_mmr_task = Task::perform(get_player_mmr(self.shard.clone(), player.subject.clone(), self.auth_token.clone(), 
                            self.entitlement_token.clone(), self.version.clone()), Message::ResolveEnemyPeakRankDone);
                    tasks.push(player_mmr_task);
                }
            }
            Task::batch(tasks)
        } else {
            Task::none()
        }
    }


    fn resolve_ally_player_history(&mut self, json: CompUpdatesResponse) -> Task<Message> {
        let mut i_task: Task<Message> = Task::none();
        if let Some(rank) = self.rank_map.get(&json.matches[0].tier_after_update) {
            if let Some(task) = icon_task(&rank.1, &self.icon_cache) {
                i_task = task;
            }
        }
        if let Some(ally) = self.ally_info.get_mut(&json.subject) {

            ally.4 = json.matches[0].ranked_rating_after_update;
        }

        let mut tasks = Vec::new();
        tasks.push(i_task);
        let mut index = 0;
        for comp_match in &json.matches {
            let puuid = json.subject.clone();
            let win_loss_task = Task::perform(get_match_details(self.shard.clone(), comp_match.match_id.clone(), 
                        self.auth_token.clone(), self.entitlement_token.clone(), self.version.clone()), move |result| {
                Message::ResolveAllyPlayerWinLossDone(result, puuid, true, index)
            });
            tasks.push(win_loss_task);
            index += 1;
        }

        Task::batch(tasks)
    }

    fn resolve_enemy_player_history(&mut self, json: CompUpdatesResponse) -> Task<Message> {
        let mut i_task: Task<Message> = Task::none();
        if let Some(rank) = self.rank_map.get(&json.matches[0].tier_after_update) {
            if let Some(task) = icon_task(&rank.1, &self.icon_cache) {
                i_task = task;
            }
        }
        if let Some(enemy) = self.enemy_info.get_mut(&json.subject) {

            enemy.4 = json.matches[0].ranked_rating_after_update;
        }

        let mut tasks = Vec::new();
        tasks.push(i_task);
        let mut index = 0;
        for comp_match in &json.matches {
            let puuid = json.subject.clone();
            let win_loss_task = Task::perform(get_match_details(self.shard.clone(), comp_match.match_id.clone(), 
                        self.auth_token.clone(), self.entitlement_token.clone(), self.version.clone()), move |result| {
                Message::ResolveEnemyPlayerWinLossDone(result, puuid, false, index)
            });
            tasks.push(win_loss_task);
            index += 1;
        }

        Task::batch(tasks)
    }

    fn resolve_ally_peak(&mut self, json: PlayerMMRResponse) -> Task<Message> {
        if let Some(seasons) = json.queue_skills.competitive.seasonal_info_by_season_id.as_object() {
            for (_id, season) in seasons {
                if let Some(ally) = self.ally_info.get_mut(&json.subject) {
                    if season["Rank"].as_u64().unwrap_or(0) > ally.3 {
                        ally.3 = season["Rank"].as_u64().unwrap_or(0);
                    }
                }
            }
        }

        if let Some(ally) = self.ally_info.get(&json.subject) {
            if let Some(r) = self.rank_map.get(&ally.3) {
                if let Some(task) = icon_task(&r.1, &self.icon_cache) {
                    return task
                }
            }
        }
        
        
        Task::none()
    }
    
    fn resolve_enemy_peak(&mut self, json: PlayerMMRResponse) -> Task<Message> {
        if let Some(seasons) = json.queue_skills.competitive.seasonal_info_by_season_id.as_object() {
            for (_id, season) in seasons {
                if let Some(enemy) = self.enemy_info.get_mut(&json.subject) {
                    if season["Rank"].as_u64().unwrap_or(0) > enemy.3 {
                        enemy.3 = season["Rank"].as_u64().unwrap_or(0);
                    }
                }
            }
        }

        if let Some(enemy) = self.enemy_info.get(&json.subject) {
            if let Some(r) = self.rank_map.get(&enemy.3) {
                if let Some(task) = icon_task(&r.1, &self.icon_cache) {
                    return task
                }
            }
        }
        Task::none()
    }

    fn resolve_match_details(&mut self, json: MatchDetailsResponse, puuid: String, is_ally: bool, index: usize) -> Task<Message> {
        if !self.match_completed {
            // resolve win/loss
            let mut team_id = String::new();
            for player in &json.players {
                if player.subject.contains(&puuid) {
                    team_id = player.team_id.clone();
                    break;
                }
            }

            let mut won_team = String::new();
            for team in &json.teams {
                if team.won {
                    won_team = team.team_id.clone();
                    break;
                }
            }

            let record: i8 = if won_team.is_empty() {
                return Task::none();
            } else if won_team.contains(&team_id) {
                1
            } else {
                -1
            };
            
            if is_ally {
                if let Some(ally) = self.ally_info.get_mut(&puuid) {
                    ally.6[index] = record;
                }
            } else {
                if let Some(enemy) = self.enemy_info.get_mut(&puuid) {
                    enemy.6[index] = record;
                }
            }
        } else {
            //party ids
            let mut party_ids = Vec::new();
            for player in &json.players {
                party_ids.push(player.party_id.clone());
                if let Some(ally) = self.ally_info.get_mut(&player.subject) {
                    ally.5 = player.party_id.clone();
                }
                
                if let Some(enemy) = self.enemy_info.get_mut(&player.subject) {
                    enemy.5 = player.party_id.clone();
                }
            }
            let index_length = party_ids.len() - 1;
            'outer: for i in 0..index_length {
                if self.party_map.contains_key(&party_ids[i]) {
                     continue;
                }
                for j in i+1..=index_length {
                    if self.party_map.contains_key(&party_ids[j]) {
                        continue;
                    }
                    if party_ids[i] == party_ids[j] {
                        self.party_map.insert(party_ids[i].clone(), i as u8);
                        continue 'outer;
                    }
                }
            }
        }

        Task::none()
    }

    fn update(&mut self, message:Message) -> Task<Message> {
        match message {
            Message::Agents(json) => {
                self.agents_map = json.data.into_iter().map(|a| (a.uuid, (a.display_name, a.display_icon))).collect();
                Task::none()
            }
            Message::Ranks(json) => {
                self.rank_map = json.tiers.into_iter().map(|r| (r.tier, (r.tier_name, r.small_icon))).collect();
                Task::none()
            }
            Message::ImageLoaded(url, handle) => {
                self.icon_cache.insert(url, handle);
                Task::none()
            }
            Message::SetPlayer(result) => match result {
                Ok((status, json)) => {
                    if https::is_auth_error(status) {
                        let basic_auth = basic_encode(&self.password);
                        return Task::perform(main_player_json(self.port, basic_auth.clone(), true), Message::SetPlayer);
                    }
                    self.player_name = json.game_name;
                    self.player_tag = json.game_tag;
                    self.puuid = json.puuid;
                    Task::none()
                }
                Err(e) => {
                    println!("Main player error: {}", e);
                    Task::none()
                }
            }
            Message::SetToken(result) => match result {
                Ok((status, json)) => {
                    if https::is_auth_error(status) {
                        let basic_auth = basic_encode(&self.password);
                        return Task::perform(token_json(self.port, basic_auth.clone()), Message::SetToken);
                    }
                    if !json.access_token.is_empty() {
                        self.auth_token = json.access_token;
                        self.entitlement_token = json.token;
                    }
                    self.retry_pending()
                }
                Err(e) => {
                    println!("Token error: {}", e);
                    Task::none()
                }
            }
            Message::WsEvent(event) => {
                if event.data.service.contains("match-details") {
                    self.match_completed = true;
                    self.last_event = Some(event.data);

                    let mut ally_ids = Vec::new();
                    let mut enemy_ids = Vec::new();
                    for player in &self.ally_players {
                        if player.player_identity.incognito {
                            ally_ids.push(player.subject.clone());
                        }
                    }
                    for player in &self.enemy_players {
                        if player.player_identity.incognito {
                            enemy_ids.push(player.subject.clone());
                        }
                    }

                    let mut tasks: Vec<Task<Message>> = Vec::new();

                    let match_detail_task = Task::perform(
                        get_match_details(self.shard.clone(), self.pregame_match_id.clone().unwrap_or_default(), 
                            self.auth_token.clone(), self.entitlement_token.clone(), self.version.clone()), 
                        Message::MatchDetailsDone);
                    tasks.push(match_detail_task);

                    if !ally_ids.is_empty() {
                        let ally_task = Task::perform(resolve_names(self.match_completed, self.shard.clone(), ally_ids, 
                                self.auth_token.clone(), self.entitlement_token.clone(), self.version.clone()), 
                            Message::ResolveAllyDone);
                        tasks.push(ally_task);
                    }

                    if !enemy_ids.is_empty() {
                        let enemy_task = Task::perform(resolve_names(self.match_completed, self.shard.clone(), enemy_ids, 
                                self.auth_token.clone(), self.entitlement_token.clone(), self.version.clone()), 
                            Message::ResolveEnemyDone);
                        tasks.push(enemy_task);
                    }

                    return Task::batch(tasks)
                }
                if let Some(match_id) = event.data.resource.rsplit('/').next() {
                    self.pregame_match_id = Some(match_id.to_string());
                }
                if let Some(id) = &self.pregame_match_id {
                    println!("Match ID found: {}", id);
                    let mut last_id = String::new();
                    if let Some(last_event) = &self.last_event {
                        if let Some(p_id) = last_event.resource.rsplit('/').next() {
                            last_id = p_id.to_string();
                        }
                    }
                    // clears team data if previous pregame was completed or dodged/terminated
                    if self.match_completed || !id.contains(&last_id) {
                        self.ally_players.clear();
                        self.enemy_players.clear();
                        self.ally_info.clear();
                        self.enemy_info.clear();
                        self.party_map.clear();
                        self.match_completed = false;
                    }
                    self.last_event = Some(event.data);
                    let path = format!("/pregame/v1/matches/{}", id);
                    Task::perform(pregame_json(self.region.clone(), self.shard.clone(), path, self.auth_token.clone(), self.entitlement_token.clone(), self.version.clone()), 
                        Message::PregameDone)
                } else {
                    self.last_event = Some(event.data);
                    Task::none()
                }
            }
            Message::LockfileFound(port, password) => {
                self.lockfile = true;
                self.port = port;
                self.password = password.clone();
                let basic_auth = basic_encode(&password);
                Task::batch([
                    Task::perform(main_player_json(port, basic_auth.clone(), false), Message::SetPlayer),
                    Task::perform(token_json(port, basic_auth), Message::SetToken),
                ])
            }
            Message::ClientLost => {
                self.lockfile = false;
                self.auth_token.clear();
                self.entitlement_token.clear();
                self.pregame_match_id = None;
                self.ally_players.clear();
                self.enemy_players.clear();
                self.ally_info.clear();
                self.enemy_info.clear();
                self.party_map.clear();
                Task::none()
            }
            Message::PregameDone(result) => match result {
                Ok((status, data)) => {
                    if https::is_auth_error(status) {
                        let id = self.pregame_match_id.clone().unwrap_or_default();
                        return self.refresh_and_retry(Pending::Pregame(id));
                    }
                    self.match_data_loaded(data)
                }
                Err(e) => {
                    println!("Pregame request failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveAllyDone(result) => match result {
                Ok((status, names)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::Names(true));
                    }
                    self.resolve_ally(names)
                }
                Err(e) => {
                    println!("Name resolve failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveEnemyDone(result) => match result {
                Ok((status, names)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::Names(false));
                    }
                    self.resolve_enemy(names)
                }
                Err(e) => {
                    println!("Name resolve failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveAllyPlayerRRHistoryDone(result) => match result {
                Ok((status, json, puuid)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::History(puuid, true));
                    }
                    self.resolve_ally_player_history(json)
                }
                Err(e) => {
                    println!("RR history retrieval failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveEnemyPlayerRRHistoryDone(result) => match result {
                Ok((status, json, puuid)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::History(puuid, false));
                    }
                    self.resolve_enemy_player_history(json)
                }
                Err(e) => {
                    println!("RR history retrieval failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveAllyPlayerWinLossDone(result, puuid, is_ally, index) => match result {
                Ok((status, json, match_id)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::WinLoss(puuid, match_id, is_ally, index));
                    }
                    self.resolve_match_details(json, puuid, is_ally, index)
                }
                Err(e) => {
                    println!("Win/Loss error occured: {}", e);
                    Task::none()
                }
            }
            Message::ResolveEnemyPlayerWinLossDone(result, puuid, is_ally, index) => match result {
                Ok((status, json, match_id)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::WinLoss(puuid, match_id, is_ally, index));
                    }
                    self.resolve_match_details(json, puuid, is_ally, index)
                }
                Err(e) => {
                    println!("Win/Loss error occured: {}", e);
                    Task::none()
                }
            }
            Message::ResolveAllyPeakRankDone(result) => match result {
                Ok((status, json, puuid)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::Peak(puuid, true));
                    }
                    self.resolve_ally_peak(json)
                }
                Err(e) => {
                    println!("MMR response failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveEnemyPeakRankDone(result) => match result {
                Ok((status, json, puuid)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::Peak(puuid, false));
                    }
                    self.resolve_enemy_peak(json)
                }
                Err(e) => {
                    println!("MMR response failed: {}", e);
                    Task::none()
                }
            }
            Message::MatchDetailsDone(result) => match result {
                Ok((status, json, match_id)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::MatchDetails(match_id));
                    }
                    self.resolve_match_details(json, String::new(), false, 0)
                }
                Err(e) => {
                    println!("Match Details error: {}", e);
                    Task::none()
                }
            }
            Message::OpenTracker(url) => {
                Task::perform(async move { open::that_detached(&url).map_err(|e| e.to_string()) },
                Message::OpenTrackerDone)
            }
            Message::OpenTrackerDone(result) => {
                if let Err(e) = result {
                    println!("Failed to open browser: {}", e);
                }
                Task::none()
            }
            Message::Settings(message) => {
                self.settings.update(message);
                Task::none()
            }
            Message::OpenSettings => {
                self.screen = Screen::Settings;
                Task::none()
            }
            Message::ReturnMainScreen => {
                self.screen = Screen::Main;
                self.settings.saved_popup = None;
                Task::none()
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let top_bar: Row<'_, Message> = row![
            text("svTrack").size(34).width(Length::Fill),
            (self.screen == Screen::Main)
                .then(|| button("Settings").on_press(Message::OpenSettings)),
            (self.screen == Screen::Settings)
                .then(|| button("Back").on_press(Message::ReturnMainScreen))
        ].width(Length::Fill).height(50).align_y(Vertical::Center).padding(5).spacing(10);

        let content: Element<'_, Message> = match self.screen {
            Screen::Main => self.main_screen(),
            Screen::Settings => {
                let settings_view: Element<'_, settings::Message> = self.settings.view();
                settings_view.map(Message::Settings)
            }
        };

        column![
            top_bar,
            rule::horizontal(4),
            content,
        ]
        .into()
    }

    fn main_screen(&self) -> Element<'_, Message> {
        const BLUE_TEAM: Color = color!(0x5772bf);
        const RED_TEAM: Color = color!(0xb95747);
        const GREEN_WIN: Color = color!(0x14ad66);
        const RED_LOSS: Color = color!(0xd8323f);
        const GREY: Color = color!(0x8d8d8d);

        let mut count = 1;

        let mut ally_row = iced::widget::row::Row::new().height(Length::Fixed(200.0)).align_y(Vertical::Center).spacing(15).padding(5);
        let mut ally_column = iced::widget::Column::new().spacing(10).padding(5);

        for ally_player in &self.ally_players {
            let mut in_party = false;
            let mut player_party = String::new();
            let mut agent_name = String::new();
            let mut rank_name = String::new();
            let mut peak_rank = String::new();
            let mut agent_icon: Image<image::Handle> = image(concat!(env!("CARGO_MANIFEST_DIR"), "/images/question-mark-96.png")).width(50);

            let mut current_rank_row = iced::widget::row::Row::new().spacing(3).align_y(Vertical::Center);
            let mut peak_rank_row = iced::widget::row::Row::new().spacing(3).align_y(Vertical::Center);
            let mut rr_history_row = iced::widget::row::Row::new().spacing(5);
            
            let mut name_el: Element<'_, Message> = text("").into();

            if let Some(ally) = self.ally_info.get(&ally_player.subject) {
                if let Some(agent) = self.agents_map.get(&ally_player.character_id) {
                    agent_name = agent.0.clone();

                    if let Some(url) = agent.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            agent_icon = image(handle.clone()).width(50).content_fit(ContentFit::Contain);
                        }
                    }
                }
                if let Some(rank) = self.rank_map.get(&ally_player.competitive_tier) {
                    rank_name = rank.0.clone();

                    rank_name = rank_name.chars().next()
                        .map(|first| first.to_uppercase().to_string() + &rank_name[first.len_utf8()..].to_lowercase())
                        .unwrap_or_default();

                    if let Some(url) = rank.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            let rank_image = image(handle.clone()).width(25).content_fit(ContentFit::Contain);
                            current_rank_row = current_rank_row.push(text("Current: ").size(12));
                            current_rank_row = current_rank_row.push(rank_image);
                        }
                    }
                }

                current_rank_row = current_rank_row.push(text!("{} {} RR", rank_name, ally.4).size(12));

                if let Some(peak) = self.rank_map.get(&ally.3) {
                    peak_rank = peak.0.clone();

                    peak_rank = peak_rank.chars().next()
                        .map(|first| first.to_uppercase().to_string() + &peak_rank[first.len_utf8()..].to_lowercase())
                        .unwrap_or_default();

                    if let Some(url) = peak.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            let peak_image = image(handle.clone()).width(25).content_fit(ContentFit::Contain);
                            peak_rank_row = peak_rank_row.push(text("Peak: ").size(12));
                            peak_rank_row = peak_rank_row.push(peak_image);
                        }
                    }
                }
                peak_rank_row = peak_rank_row.push(text(peak_rank.clone()).size(12));

                for record in &ally.6 {
                    let dub: i8 = 0;
                    if record > &dub {
                        rr_history_row = rr_history_row.push(text("W").size(12).color(GREEN_WIN));
                    } else if record < &dub {
                        rr_history_row = rr_history_row.push(text("L").size(12).color(RED_LOSS));
                    } else {
                        rr_history_row = rr_history_row.push(text("D").size(12).color(GREY));
                    }
                }
                
                if ally_player.subject == self.puuid {
                    name_el = link::link(
                        format!("{}#{} - You", self.player_name.clone(), self.player_tag.clone()), 
                        Message::OpenTracker(
                            match self.settings.tracker_pref {
                                TrackerPref::VtlLol => link::vtl_url(&self.puuid),
                                TrackerPref::TrackerGG => link::trackergg_url(&self.player_name, &self.player_tag),
                            }
                        )
                        );
                } else if !ally_player.player_identity.incognito {
                    if !ally.0.is_empty() && !ally.1.is_empty() {
                        name_el = link::link(
                            format!("{}#{}", ally.0, ally.1), 
                            Message::OpenTracker(
                                match self.settings.tracker_pref {
                                    TrackerPref::VtlLol => link::vtl_url(&ally_player.subject),
                                    TrackerPref::TrackerGG => link::trackergg_url(&ally.0, &ally.1),
                                }
                            )
                            );
                    }
                } else if self.match_completed {
                    if !ally.0.is_empty() && !ally.1.is_empty() {
                        name_el = link::link(
                            format!("{}#{}", ally.0, ally.1), 
                            Message::OpenTracker(
                                match self.settings.tracker_pref {
                                    TrackerPref::VtlLol => link::vtl_url(&ally_player.subject),
                                    TrackerPref::TrackerGG => link::trackergg_url(&ally.0, &ally.1),
                                }
                            )
                            );
                    }
                } else if self.agents_map.contains_key(&ally_player.character_id) {
                    name_el = text(format!("{} 󰈉 ", agent_name)).into();
                } else {
                    name_el = text(format!("Player {} 󰈉 ", count)).into();
                }

                if let Some(party_num) = self.party_map.get(&ally.5) {
                    in_party = true;
                    player_party = format!("Party: {}", party_num);
                }
            }

            let lvl = if ally_player.player_identity.hide_account_level {
                " Lvl 󰈉 ".to_string()
            } else {
                format!(" Lvl {}", ally_player.player_identity.account_level)
            };

            let agent_column = column![
                agent_icon,
                (in_party).then(|| text(player_party))
            ].spacing(5);

            let player_name_row = row![name_el, text(lvl)];

            match self.settings.layout_pref {
                TeamLayoutPref::Horizontal => {
                    ally_row = ally_row.push(agent_column);
                    ally_row = ally_row.push(column![
                        scrollable(player_name_row).direction(
                            scrollable::Direction::Horizontal(
                                scrollable::Scrollbar::hidden(),
                            )
                        ),
                        (ally_player.player_identity.incognito == false)
                        .then(|| text(agent_name).size(12)),
                        (self.is_ranked)
                        .then(|| current_rank_row),
                        (self.is_ranked)
                        .then(|| peak_rank_row),
                        (self.is_ranked)
                        .then(|| rr_history_row),
                    ].width(Length::Fixed(220.0)));
                    if count != 5 {
                        ally_row = ally_row.push(rule::vertical(1));
                    }
                }
                TeamLayoutPref::Vertical => {
                    ally_column = ally_column.push(row![
                        agent_column,
                        column![
                            player_name_row,
                            (ally_player.player_identity.incognito == false)
                            .then(|| text(agent_name).size(12))
                        ].width(Length::Fixed(300.0)),
                        (self.is_ranked)
                        .then(|| current_rank_row),
                        (self.is_ranked)
                        .then(|| peak_rank_row),
                        (self.is_ranked)
                        .then(|| rr_history_row),
                    ].spacing(5).align_y(Vertical::Center));
                    if count != 5 {
                        ally_column = ally_column.push(rule::horizontal(1));
                    }
                }
            }

            count += 1;
        }

        let mut enemy_row = iced::widget::row::Row::new().height(Length::Fixed(200.0)).align_y(Vertical::Center).spacing(15).padding(5);
        let mut enemy_column = iced::widget::Column::new().spacing(15).padding(5);

        count = 1;

        for enemy_player in &self.enemy_players {
            let mut in_party = false;
            let mut player_party = String::new();
            let mut agent_name = String::new();
            let mut rank_name = String::new();
            let mut peak_rank = String::new();
            let mut agent_icon: Image<image::Handle> = image(concat!(env!("CARGO_MANIFEST_DIR"), "/images/question-mark-96.png")).width(50);

            let mut current_rank_row = iced::widget::row::Row::new().spacing(3).align_y(Vertical::Center);
            let mut peak_rank_row = iced::widget::row::Row::new().spacing(3).align_y(Vertical::Center);

            let mut rr_history_row = iced::widget::row::Row::new().spacing(5);

            let mut name_el: Element<'_, Message> = text("").into();

            if let Some(enemy) = self.enemy_info.get(&enemy_player.subject) {
                if let Some(agent) = self.agents_map.get(&enemy_player.character_id) {
                    agent_name = agent.0.clone();

                    if let Some(url) = agent.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            agent_icon = image(handle.clone()).width(50).content_fit(ContentFit::Contain);
                        }
                    }
                }

                if let Some(rank) = self.rank_map.get(&enemy_player.competitive_tier) {
                    rank_name = rank.0.clone();

                    rank_name = rank_name.chars().next()
                        .map(|first| first.to_uppercase().to_string() + &rank_name[first.len_utf8()..].to_lowercase())
                        .unwrap_or_default();

                    if let Some(url) = rank.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            let rank_image = image(handle.clone()).width(25).content_fit(ContentFit::Contain);
                            current_rank_row = current_rank_row.push(text("Current: ").size(12));
                            current_rank_row = current_rank_row.push(rank_image);
                        }
                    }
                }

                current_rank_row = current_rank_row.push(text!("{} {} RR", rank_name, enemy.4).size(12));

                if let Some(peak) = self.rank_map.get(&enemy.3) {
                    peak_rank = peak.0.clone();

                    peak_rank = peak_rank.chars().next()
                        .map(|first| first.to_uppercase().to_string() + &peak_rank[first.len_utf8()..].to_lowercase())
                        .unwrap_or_default();

                    if let Some(url) = peak.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            let peak_image = image(handle.clone()).width(25).content_fit(ContentFit::Contain);
                            peak_rank_row = peak_rank_row.push(text("Peak: ").size(12));
                            peak_rank_row = peak_rank_row.push(peak_image);
                        }
                    }
                }
                peak_rank_row = peak_rank_row.push(text(peak_rank.clone()).size(12));

                for record in &enemy.6 {
                    let dub: i8 = 0;
                    if record > &dub {
                        rr_history_row = rr_history_row.push(text("W").size(12).color(GREEN_WIN));
                    } else if record < &dub {
                        rr_history_row = rr_history_row.push(text("L").size(12).color(RED_LOSS));
                    } else {
                        rr_history_row = rr_history_row.push(text("D").size(12).color(GREY));
                    }
                }

                if !enemy_player.player_identity.incognito {
                    if !enemy.0.is_empty() && !enemy.1.is_empty() {
                        name_el = link::link(
                            format!("{}#{}", enemy.0, enemy.1), 
                            Message::OpenTracker(
                                match self.settings.tracker_pref {
                                    TrackerPref::VtlLol => link::vtl_url(&enemy_player.subject),
                                    TrackerPref::TrackerGG => link::trackergg_url(&enemy.0, &enemy.1),
                                }
                            )
                        );
                    }
                } else if self.match_completed {
                    if !enemy.0.is_empty() && !enemy.1.is_empty() {
                        name_el = link::link(
                            format!("{}#{}", enemy.0, enemy.1), 
                            Message::OpenTracker(
                                match self.settings.tracker_pref {
                                    TrackerPref::VtlLol => link::vtl_url(&enemy_player.subject),
                                    TrackerPref::TrackerGG => link::trackergg_url(&enemy.0, &enemy.1),
                                }
                            )
                        );
                    }
                } else if self.agents_map.contains_key(&enemy_player.character_id) {
                    name_el = text(format!("{} 󰈉 ", agent_name)).into();
                } else {
                    name_el = text(format!("Player {} 󰈉 ", count)).into();
                }


                if let Some(party_num) = self.party_map.get(&enemy.5) {
                    in_party = true;
                    player_party = format!("Party: {}", party_num);
                }
            }

            let lvl = if enemy_player.player_identity.hide_account_level {
                " Lvl 󰈉 ".to_string()
            } else {
                format!(" Lvl {}", enemy_player.player_identity.account_level)
            };

            let agent_column = column![
                agent_icon,
                (in_party).then(|| text(player_party))
            ].spacing(5);

            let player_name_row = row![name_el, text(lvl)];

            match self.settings.layout_pref {
                TeamLayoutPref::Horizontal => {
                    enemy_row = enemy_row.push(agent_column);
                    enemy_row = enemy_row.push(column![
                        scrollable(player_name_row).direction(scrollable::Direction::Horizontal(
                                scrollable::Scrollbar::hidden(),
                        )),
                        (enemy_player.player_identity.incognito == false)
                        .then(|| text(agent_name).size(12)),
                        (self.is_ranked)
                        .then(|| current_rank_row),
                        (self.is_ranked)
                        .then(|| peak_rank_row),
                        (self.is_ranked)
                        .then(|| rr_history_row),
                    ].width(Length::Fixed(220.0)));
                    if count != 5 {
                        enemy_row = enemy_row.push(rule::vertical(1));
                    }
                }
                TeamLayoutPref::Vertical => {
                    enemy_column = enemy_column.push(row![
                        agent_column,
                        column![
                            player_name_row,
                            (enemy_player.player_identity.incognito == false)
                            .then(|| text(agent_name).size(12))
                        ].width(Length::Fixed(300.0)),
                        (self.is_ranked)
                        .then(|| current_rank_row),
                        (self.is_ranked)
                        .then(|| peak_rank_row),
                        (self.is_ranked)
                        .then(|| rr_history_row),
                    ].spacing(5).align_y(Vertical::Center));
                    if count != 5 {
                        enemy_column = enemy_column.push(rule::horizontal(1));
                    }
                }
            }
            count += 1;
        }

        let ally_element: Element<'_, Message> = match self.settings.layout_pref {
            TeamLayoutPref::Horizontal => {
                let ally_row_scrollable = scrollable(ally_row).horizontal();
                ally_row_scrollable.into()
            }
            TeamLayoutPref::Vertical => ally_column.into(),
        };

        let enemy_element: Element<'_, Message> = match self.settings.layout_pref {
            TeamLayoutPref::Horizontal => {
                let enemy_row_scrollable = scrollable(enemy_row).horizontal();
                enemy_row_scrollable.into()
            }
            TeamLayoutPref::Vertical => enemy_column.into(),
        };

        column![
            (self.lockfile == true)
                .then(|| text!("Welcome, {}#{}", self.player_name, self.player_tag)),
            (self.lockfile == false)
                .then(|| text("Waiting for Riot Client to open...")),
            text("Match Details Below").font(Font {
                weight: font::Weight::Bold,
                ..Font::DEFAULT
            }),
            scrollable(column![
                Container::new("Your Team")
                    .align_x(Horizontal::Center)
                    .width(Length::Fill)
                    .style(|_| 
                        container::background(Background::Color(BLUE_TEAM))),
                Container::new(ally_element)
                    .height(Length::Shrink)
                    .style(container::bordered_box),
                Container::new("Enemy Team")
                    .align_x(Horizontal::Center)
                    .width(Length::Fill)
                    .style(|_| 
                        container::background(Background::Color(RED_TEAM))),
                Container::new(enemy_element)
                    .height(Length::Shrink)
                    .style(container::bordered_box),
            ].spacing(20))
        ]
        .width(Length::Fill)
        .spacing(20)
        .padding(5)
        .into()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Screen {
    #[default]
    Main,
    Settings,
}

impl Screen {
    pub fn title(self) -> &'static str {
        match self {
            Screen::Main => "svTrack",
            Screen::Settings => "svTrack - Settings",
        }
    }
}

fn icon_task(url: &Option<String>, cache: &HashMap<String, image::Handle>) -> Option<Task<Message>> {
    let url = url.as_ref()?;
    if cache.contains_key(url) { return None; }
    let url = url.clone();
    Some(Task::perform(load_image(url), |(u, b)| Message::ImageLoaded(u, b),))
}

fn basic_encode(password: &str) -> String {
    let mut riot_pass = "riot:".to_string();
    riot_pass.push_str(password);
    let b64 = general_purpose::STANDARD.encode(&riot_pass);
    let mut basic_auth = "Basic ".to_string();
    basic_auth.push_str(&b64);

    basic_auth
}

fn decode<T: DeserializeOwned + Default>(json: serde_json::Value) -> T {
    serde_json::from_value(json).unwrap_or_default()
}

// local
async fn main_player_json(port: u32, basic_auth: String, is_retry: bool) -> Result<(u16, MainPlayerData), String> {
    if is_retry {
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    let (status, json) = https::local_get(port, &basic_auth, "/chat/v1/session").await
        .map_err(|e| e.to_string())?;

    Ok((status, decode(json)))
}

async fn token_json(port: u32, basic_auth: String) -> Result<(u16, Tokens), String> {
    let (status, json) = https::local_get(port, &basic_auth, "/entitlements/v1/token").await
        .map_err(|e| e.to_string())?;

    Ok((status, decode(json)))
}

// remote 
async fn pregame_json(
    region: String, 
    shard: String, 
    path: String, 
    auth_token: String, 
    entitlement_token: String, 
    version: String
) -> Result<(u16, PregameData), String> {
    let (status, json) = https::glz_get(&region, &shard, &path, &auth_token, &entitlement_token, &version).await
        .map_err(|e| e.to_string())?;
    
    Ok((status, decode(json)))
}

// pub async fn get_party_id(
//     region: String,
//     shard: String,
//     puuid: String,
//     auth_token: String,
//     entitlement_token: String,
//     version: String
// ) -> Result<(u16, PartyData, String), String> {
//     let party_path = format!("/parties/v1/players/{}", puuid);
//     let (status, json) = https::glz_get(&region, &shard, &party_path, &auth_token, &entitlement_token, &version).await
//         .map_err(|e| e.to_string())?;
//
//     Ok((status, decode(json), puuid))
// }

async fn resolve_names(
    match_completed: bool,
    shard: String, 
    body: Vec<String>, 
    auth_token: String, 
    entitlement_token: String, 
    version: String
) -> Result<(u16, Vec<PlayerNameEntry>), String> {
    if match_completed {
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    let (status, json) = https::pd_put(&shard, "/name-service/v2/players", body, &auth_token, &entitlement_token, &version).await
        .map_err(|e| e.to_string())?;

    Ok((status, decode(json)))
}

async fn rr_history(
    shard: String, 
    puuid: String,
    auth_token: String, 
    entitlement_token: String, 
    version: String
) -> Result<(u16, CompUpdatesResponse, String), String> {
    let querystring = vec![("queue", "competitive"), ("endIndex", "5")];

    let comp_up_path = format!("/mmr/v1/players/{}/competitiveupdates", puuid);
    let (status, json) = https::pd_get(&shard, &comp_up_path, querystring, &auth_token, &entitlement_token, &version).await
        .map_err(|e| e.to_string())?;
    
    Ok((status, decode(json), puuid))
}

async fn get_player_mmr(
    shard: String, 
    puuid: String, 
    auth_token: String, 
    entitlement_token: String, 
    version: String
) -> Result<(u16, PlayerMMRResponse, String), String> {
    let querystring = Vec::new();

    let player_mmr_path = format!("/mmr/v1/players/{}", puuid);
    let (status, json) = https::pd_get(&shard, &player_mmr_path, querystring, &auth_token, &entitlement_token, &version).await
        .map_err(|e| e.to_string())?;

    Ok((status, decode(json), puuid))
}

// after match ends 
async fn get_match_details(
    shard: String,
    match_id: String,
    auth_token: String,
    entitlement_token: String,
    version: String
) -> Result<(u16, MatchDetailsResponse, String), String> {
    tokio::time::sleep(Duration::from_secs(3)).await;
    
    let querystring = Vec::new();

    let match_path = format!("/match-details/v1/matches/{}", match_id);
    let (status, json) = https::pd_get(&shard, &match_path, querystring, &auth_token, &entitlement_token, &version).await
        .map_err(|e| e.to_string())?;

    Ok((status, decode(json), match_id))
}

// valorant-api agents 
async fn get_agents(path: String) -> AgentsResponse {
    let json = https::val_api_get(&path).await.unwrap_or_default();
    let data: AgentsResponse = serde_json::from_value(json).unwrap_or_default();

    data
}

//valorant-api ranks 
async fn get_ranks(path: String) -> RankData {
    let json = https::val_api_get(&path).await.unwrap_or_default();
    let data: RanksResponse = serde_json::from_value(json).unwrap_or_default();

    data.data
}

async fn load_image(url: String) -> (String, image::Handle) {
    let image = https::fetch_image(&url).await.unwrap_or_default();
    let image_handle = image::Handle::from_bytes(image);

    (url, image_handle)
}
