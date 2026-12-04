mod https;
mod websocket;
mod readfile;
mod model;

use std::{collections::HashMap, time::Duration};

use base64::engine::{general_purpose, Engine};
use readfile::{read_lockfile, read_shooter_log};
use iced::{ContentFit, Element, Font, Length, Subscription, Task, color, font, widget::{Image, Row, column, image, row, text}};
use serde::de::DeserializeOwned;

use crate::model::*;

fn main() -> iced::Result {
    iced::application(Svtrack::boot, Svtrack::update, Svtrack::view)
        .title(Svtrack::title)
        .theme(iced::Theme::CatppuccinMocha)
        .centered()
        .subscription(Svtrack::subscription)
        .run()
}

struct Svtrack {
    lockfile: bool,
    pending: Option<Pending>,
    // local
    agents_map: HashMap<String, (String, Option<String>)>, // k=uuid, v=(displayName, displayIconURL)
    rank_map: HashMap<u64, (String, Option<String>)>, // k=uuid, v=(tier_name, displayIconURL)
    icon_cache: HashMap<String, image::Handle>, // k=displayIconURL, v = image handle
    port: u16,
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
    // k=puuid, v=(name, tag, agent uuid, peak rank rr_history)
    ally_info: HashMap<String, (String, String, String, u64, Vec<CompMatches>)>, 
    enemy_players: Vec<PregamePlayer>,
    // // k=puuid, v=(name, tag, agent uuid, peak rank, rr_history)
    enemy_info: HashMap<String, (String, String, String, u64, Vec<CompMatches>)>, 
}

#[derive(Debug, Clone)]
pub enum Message {
    Agents(AgentsResponse),
    Ranks(RankData),
    ImageLoaded(String, image::Handle),
    SetPlayer(MainPlayerData),
    SetToken(Tokens),
    WsEvent(MessagingEvent),
    LockfileFound(u16, String),
    ClientLost,
    PregameDone(Result<(u16, PregameData), String>),
    ResolveAllyDone(Result<(u16, Vec<PlayerNameEntry>), String>),
    ResolveEnemyDone(Result<(u16, Vec<PlayerNameEntry>), String>),
    ResolveAllyPlayerRRHistoryDone(Result<(u16, CompUpdatesResponse), String>),
    ResolveEnemyPlayerRRHistoryDone(Result<(u16, CompUpdatesResponse), String>),
    ResolveAllyPeakRankDone(Result<(u16, PlayerMMRResponse), String>),
    ResolveEnemyPeakRankDone(Result<(u16, PlayerMMRResponse), String>),
}

enum Pending {
    Pregame(String),
    Names(bool), // true = ally, false = enemy
    History(bool), // true = ally, false = enemy
    Peak(bool), // true = ally, false = enemy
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
        "svTrack".to_string()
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
            Some(Pending::History(is_ally)) => {
                let mut tasks = Vec::new();
                if is_ally {
                    for player in &self.ally_players {
                        let comp_up_path = format!("/mmr/v1/players/{}/competitiveupdates", player.subject);
                        let rr_task = Task::perform(rr_history(self.shard.clone(), comp_up_path, self.auth_token.clone(), self.entitlement_token.clone(), 
                                self.version.clone()), Message::ResolveAllyPlayerRRHistoryDone);
                        tasks.push(rr_task);
                    }
                } else {
                    for player in &self.enemy_players {
                        let comp_up_path = format!("/mmr/v1/players/{}/competitiveupdates", player.subject);
                        let rr_task = Task::perform(rr_history(self.shard.clone(), comp_up_path, self.auth_token.clone(), self.entitlement_token.clone(), 
                                self.version.clone()), Message::ResolveEnemyPlayerRRHistoryDone);
                        tasks.push(rr_task);
                    }
                }

                Task::batch(tasks)
            }
            Some(Pending::Peak(is_ally)) => {
                let mut tasks = Vec::new();
                if is_ally {
                    for player in &self.ally_players {
                        let player_mmr_path = format!("/mmr/v1/players/{}", player.subject);
                        let player_mmr_task = Task::perform(get_player_mmr(self.shard.clone(), player_mmr_path, self.auth_token.clone(), 
                                self.entitlement_token.clone(), self.version.clone()), Message::ResolveAllyPeakRankDone);
                        tasks.push(player_mmr_task);
                    }
                } else {
                    for player in &self.enemy_players{
                        let player_mmr_path = format!("/mmr/v1/players/{}", player.subject);
                        let player_mmr_task = Task::perform(get_player_mmr(self.shard.clone(), player_mmr_path, self.auth_token.clone(), 
                                self.entitlement_token.clone(), self.version.clone()), Message::ResolveEnemyPeakRankDone);
                        tasks.push(player_mmr_task);
                    }
                }

                Task::batch(tasks)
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
                if !self.ally_info.is_empty() {
                    if let Some(value) = self.ally_info.get_mut(&player.subject) {
                        value.2 = player.character_id.clone();
                    }
                    if let Some(agent) = self.agents_map.get(&player.character_id) {
                        if let Some(icon_task) = icon_task(&agent.1, &self.icon_cache) {
                            tasks.push(icon_task);
                        }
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
                0, Vec::new()));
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
                    0, Vec::new()));
                }
                if self.is_ranked {
                    let comp_up_path = format!("/mmr/v1/players/{}/competitiveupdates", player.subject);
                    let rr_task = Task::perform(rr_history(self.shard.clone(), comp_up_path, self.auth_token.clone(), self.entitlement_token.clone(), 
                            self.version.clone()), Message::ResolveAllyPlayerRRHistoryDone);
                    tasks.push(rr_task);

                    let player_mmr_path = format!("/mmr/v1/players/{}", player.subject);
                    let player_mmr_task = Task::perform(get_player_mmr(self.shard.clone(), player_mmr_path, self.auth_token.clone(), 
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
                0, Vec::new()));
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
                    0, Vec::new()));
                }
                if self.is_ranked {
                    let comp_up_path = format!("/mmr/v1/players/{}/competitiveupdates", player.subject);
                    let rr_task = Task::perform(rr_history(self.shard.clone(), comp_up_path, self.auth_token.clone(), self.entitlement_token.clone(), 
                            self.version.clone()), Message::ResolveEnemyPlayerRRHistoryDone);
                    tasks.push(rr_task);

                    let player_mmr_path = format!("/mmr/v1/players/{}", player.subject);
                    let player_mmr_task = Task::perform(get_player_mmr(self.shard.clone(), player_mmr_path, self.auth_token.clone(), 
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

            ally.4 = json.matches;
        }
        i_task
    }

    fn resolve_enemy_player_history(&mut self, json: CompUpdatesResponse) -> Task<Message> {
        let mut i_task: Task<Message> = Task::none();
        if let Some(rank) = self.rank_map.get(&json.matches[0].tier_after_update) {
            if let Some(task) = icon_task(&rank.1, &self.icon_cache) {
                i_task = task;
            }
        }
        if let Some(enemy) = self.enemy_info.get_mut(&json.subject) {

            enemy.4 = json.matches;
        }
        i_task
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
            Message::SetPlayer(json) => {
                self.player_name = json.game_name;
                self.player_tag = json.game_tag;
                self.puuid = json.puuid;
                Task::none()
            }
            Message::SetToken(json) => {
                if !json.access_token.is_empty() {
                    self.auth_token = json.access_token;
                    self.entitlement_token = json.token;
                }
                self.retry_pending()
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
                    // clears team data if previous pregame was completed or dodged
                    if self.match_completed || !id.contains(&last_id) {
                        self.ally_players.clear();
                        self.enemy_players.clear();
                        self.ally_info.clear();
                        self.enemy_info.clear();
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
                    Task::perform(main_player_json(port, basic_auth.clone()), Message::SetPlayer),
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
                Ok((status, json)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::History(true));
                    }
                    self.resolve_ally_player_history(json)
                }
                Err(e) => {
                    println!("RR history retrieval failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveEnemyPlayerRRHistoryDone(result) => match result {
                Ok((status, json)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::History(false));
                    }
                    self.resolve_enemy_player_history(json)
                }
                Err(e) => {
                    println!("RR history retrieval failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveAllyPeakRankDone(result) => match result {
                Ok((status, json)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::Peak(true));
                    }
                    self.resolve_ally_peak(json)
                }
                Err(e) => {
                    println!("MMR response failed: {}", e);
                    Task::none()
                }
            }
            Message::ResolveEnemyPeakRankDone(result) => match result {
                Ok((status, json)) => {
                    if https::is_auth_error(status) {
                        return self.refresh_and_retry(Pending::Peak(false));
                    }
                    self.resolve_enemy_peak(json)
                }
                Err(e) => {
                    println!("MMR response failed: {}", e);
                    Task::none()
                }
            }
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let top_bar: Row<'_, Message> = row![
            text("svTrack").size(30).width(Length::Fill),
        ].width(Length::Fill).height(50).padding(5).spacing(10);

        let mut count = 1;

        let mut ally_row = iced::widget::row::Row::new().spacing(15).padding(5);

        for ally_player in &self.ally_players {
            let mut full_name = String::new();
            let mut agent_name = String::new();
            let mut rank_name = String::new();
            let mut peak_rank = String::new();
            let mut agent_icon: Image<image::Handle> = image(concat!(env!("CARGO_MANIFEST_DIR"), "/images/question-mark-96.png")).width(50);

            let mut rank_row = iced::widget::row::Row::new().spacing(3);
            let mut rr_history_row = iced::widget::row::Row::new().spacing(5);
            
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
                            rank_row = rank_row.push(rank_image);
                        }
                    }
                }

                if ally.4.is_empty() {
                    rank_row = rank_row.push(text!("{} {} RR | ", rank_name, 0).size(12));
                } else {
                    rank_row = rank_row.push(text!("{} {} RR | ", rank_name, ally.4[0].ranked_rating_after_update).size(12));
                }
                

                if let Some(peak) = self.rank_map.get(&ally.3) {
                    peak_rank = peak.0.clone();

                    peak_rank = peak_rank.chars().next()
                        .map(|first| first.to_uppercase().to_string() + &peak_rank[first.len_utf8()..].to_lowercase())
                        .unwrap_or_default();

                    if let Some(url) = peak.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            let peak_image = image(handle.clone()).width(25).content_fit(ContentFit::Contain);
                            rank_row = rank_row.push(text("Peak: ").size(12));
                            rank_row = rank_row.push(peak_image);
                        }
                    }
                }
                rank_row = rank_row.push(text(peak_rank.clone()).size(12));

                for rr_match in &ally.4 {
                    if rr_match.ranked_rating_earned > 0 {
                        rr_history_row = rr_history_row.push(text("W").size(12).color(color!(0x14ad66)));
                    } else if rr_match.ranked_rating_earned < 0 {
                        rr_history_row = rr_history_row.push(text("L").size(12).color(color!(0xd8323f)));
                    } else {
                        rr_history_row = rr_history_row.push(text("D").size(12).color(color!(0x8d8d8d)));
                    }
                }
                
                if ally_player.subject == self.puuid {
                    full_name = format!("{}#{} - You", self.player_name.clone(), self.player_tag.clone());
                } else if !ally_player.player_identity.incognito {
                    full_name = format!("{}#{}", ally.0, ally.1);
                } else {
                    if !self.match_completed {
                        if self.agents_map.contains_key(&ally_player.character_id) {
                            full_name = format!("{} 󰈉 ", agent_name);
                        } else {
                            full_name = format!("Player {} 󰈉 ", count);
                        }
                    } else {
                        full_name = format!("{}#{}", ally.0, ally.1);
                    }
                }

            }

            if ally_player.player_identity.hide_account_level {
                full_name.push_str(" Lvl 󰈉 ");
            } else {
                let lvl = format!(" Lvl {}", ally_player.player_identity.account_level);
                full_name.push_str(&lvl);
            }

            let agent_show = format!("Agent: {}", agent_name);
            ally_row = ally_row.push(agent_icon);
            ally_row = ally_row.push(column![
                text(full_name.clone()),
                (self.is_ranked)
                .then(|| rank_row),
                (self.is_ranked)
                .then(|| rr_history_row),
                (ally_player.player_identity.incognito == false)
                .then(|| text(agent_show.clone()).size(12))
            ].spacing(5));

            count += 1;
        }

        let mut enemy_row = iced::widget::row::Row::new().spacing(15).padding(5);

        for enemy_player in &self.enemy_players {
            let mut full_name = String::new();
            let mut agent_show = String::new();
            let mut rank_name = String::new();
            let mut peak_rank = String::new();
            let mut agent_icon: Image<image::Handle> = image(concat!(env!("CARGO_MANIFEST_DIR"), "/images/question-mark-96.png")).width(50);

            let mut rank_row = iced::widget::row::Row::new().spacing(3);

            let mut rr_history_row = iced::widget::row::Row::new().spacing(5);

            if let Some(enemy) = self.enemy_info.get(&enemy_player.subject) {
                if let Some(rank) = self.rank_map.get(&enemy_player.competitive_tier) {
                    rank_name = rank.0.clone();

                    rank_name = rank_name.chars().next()
                        .map(|first| first.to_uppercase().to_string() + &rank_name[first.len_utf8()..].to_lowercase())
                        .unwrap_or_default();

                    if let Some(url) = rank.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            let rank_image = image(handle.clone()).width(25).content_fit(ContentFit::Contain);
                            rank_row = rank_row.push(rank_image);
                        }
                    }
                }

                if enemy.4.is_empty() {
                    rank_row = rank_row.push(text!("{} {} RR | ", rank_name, 0).size(12));
                } else {
                    rank_row = rank_row.push(text!("{} {} RR | ", rank_name, enemy.4[0].ranked_rating_after_update).size(12));
                }

                if let Some(peak) = self.rank_map.get(&enemy.3) {
                    peak_rank = peak.0.clone();

                    peak_rank = peak_rank.chars().next()
                        .map(|first| first.to_uppercase().to_string() + &peak_rank[first.len_utf8()..].to_lowercase())
                        .unwrap_or_default();

                    if let Some(url) = peak.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            let peak_image = image(handle.clone()).width(25).content_fit(ContentFit::Contain);
                            rank_row = rank_row.push(text("Peak: ").size(12));
                            rank_row = rank_row.push(peak_image);
                        }
                    }
                }
                rank_row = rank_row.push(text(peak_rank.clone()).size(12));

                for rr_match in &enemy.4 {
                    if rr_match.ranked_rating_earned > 0 {
                        rr_history_row = rr_history_row.push(text("W").size(12).color(color!(0x14ad66)));
                    } else if rr_match.ranked_rating_earned < 0 {
                        rr_history_row = rr_history_row.push(text("L").size(12).color(color!(0xd8323f)));
                    } else {
                        rr_history_row = rr_history_row.push(text("D").size(12).color(color!(0x8d8d8d)));
                    }
                }

                if let Some(agent) = self.agents_map.get(&enemy_player.character_id) {
                    if enemy_player.player_identity.incognito {
                        if !self.match_completed {
                            full_name = format!("{} 󰈉 ", agent.0);
                        } else {
                            full_name = format!("{}#{}", enemy.0, enemy.1);
                        }
                    } else {
                        full_name = format!("{}#{}", enemy.0, enemy.1);
                    }

                    if let Some(url) = agent.1.clone() {
                        if let Some(handle) = self.icon_cache.get(&url) {
                            agent_icon = image(handle.clone()).width(50).content_fit(ContentFit::Contain);
                        }
                    }

                    agent_show = format!("Agent: {}", agent.0);
                }
            }
            if enemy_player.player_identity.hide_account_level {
                full_name.push_str(" Lvl 󰈉 ");
            } else {
                let lvl = format!(" Lvl {}", enemy_player.player_identity.account_level);
                full_name.push_str(&lvl);
            }

            enemy_row = enemy_row.push(agent_icon);
            enemy_row = enemy_row.push(column![
                text(full_name.clone()),
                (self.is_ranked)
                .then(|| rank_row),
                (self.is_ranked)
                .then(|| rr_history_row),
                (enemy_player.player_identity.incognito == false)
                .then(|| text(agent_show.clone()).size(12))
            ].spacing(5));
        }

        column![
            top_bar,
            (self.lockfile == true)
                .then(|| "lockfile is present and valid"),
            (self.lockfile == false)
                .then(|| "lockfile not detected nor valid"),
            (self.lockfile == true)
                .then(|| text!("Welcome, {}#{}", self.player_name, self.player_tag)),
            (self.lockfile == false)
                .then(|| text("Waiting for Riot Client to open...")),
            text("Match Details Below".to_string()).font(Font {
                weight: font::Weight::Bold,
                ..Font::DEFAULT
            }),
            text("Your Team".to_string()).color(color!(0x5772bf)),
            ally_row,
            text("Enemy Team".to_string()).color(color!(0xb95747)),
            enemy_row,
        ]
        .width(Length::Fill)
        .spacing(20)
        .padding(5)
        .into()
    }
}

pub fn icon_task(url: &Option<String>, cache: &HashMap<String, image::Handle>) -> Option<Task<Message>> {
    let url = url.as_ref()?;
    if cache.contains_key(url) { return None; }
    let url = url.clone();
    Some(Task::perform(load_image(url), |(u, b)| Message::ImageLoaded(u, b),))
}

pub fn basic_encode(password: &str) -> String {
    let mut riot_pass = "riot:".to_string();
    riot_pass.push_str(password);
    let b64 = general_purpose::STANDARD.encode(&riot_pass);
    let mut basic_auth = "Basic ".to_string();
    basic_auth.push_str(&b64);

    basic_auth
}

// local
pub async fn main_player_json(port: u16, basic_auth: String) -> MainPlayerData {
    let json = https::local_get(port, &basic_auth, "/chat/v1/session").await.unwrap_or_default();
    let data: MainPlayerData = serde_json::from_value(json).unwrap_or_default();

    data
}

pub async fn token_json(port: u16, basic_auth: String) -> Tokens {
    let json = https::local_get(port, &basic_auth, "/entitlements/v1/token").await.unwrap_or_default();
    let data: Tokens = serde_json::from_value(json).unwrap_or_default();

    data
}

// remote 

pub fn decode<T: DeserializeOwned + Default>(json: serde_json::Value) -> T {
    serde_json::from_value(json).unwrap_or_default()
}

pub async fn pregame_json(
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

pub async fn resolve_names(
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

pub async fn rr_history(
    shard: String, 
    path: String, 
    auth_token: String, 
    entitlement_token: String, 
    version: String
) -> Result<(u16, CompUpdatesResponse), String> {
    let querystring = vec![("queue", "competitive"), ("endIndex", "5")];

    let (status, json) = https::pd_get(&shard, &path, querystring, &auth_token, &entitlement_token, &version).await
        .map_err(|e| e.to_string())?;
    
    Ok((status, decode(json)))
}

pub async fn get_player_mmr(
    shard: String, 
    path: String, 
    auth_token: String, 
    entitlement_token: String, 
    version: String
) -> Result<(u16, PlayerMMRResponse), String> {
    let querystring = Vec::new();

    let (status, json) = https::pd_get(&shard, &path, querystring, &auth_token, &entitlement_token, &version).await
        .map_err(|e| e.to_string())?;

    Ok((status, decode(json)))
}

// valorant-api agents 
pub async fn get_agents(path: String) -> AgentsResponse {
    let json = https::val_api_get(&path).await.unwrap_or_default();
    let data: AgentsResponse = serde_json::from_value(json).unwrap_or_default();

    data
}

//valorant-api ranks 
pub async fn get_ranks(path: String) -> RankData {
    let json = https::val_api_get(&path).await.unwrap_or_default();
    let data: RanksResponse = serde_json::from_value(json).unwrap_or_default();

    data.data
}

pub async fn load_image(url: String) -> (String, image::Handle) {
    let image = https::fetch_image(&url).await.unwrap_or_default();
    let image_handle = image::Handle::from_bytes(image);

    (url, image_handle)
}
