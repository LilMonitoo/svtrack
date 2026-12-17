use serde::Deserialize;

// main player data 
#[derive(Deserialize, Debug, Clone, Default)]
pub struct MainPlayerData {
    pub game_name: String,
    pub game_tag: String,
    pub puuid: String,
}

// token struct 
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Tokens {
    pub access_token: String,
    pub token: String,
}

// websocket structs
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MessagingEvent {
    pub data: MessageData,
    pub event_type: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct MessageData {
    pub resource: String,
    pub service: String,
}

// pregame structs
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "PascalCase")]
pub struct PregameData {
    pub ally_team: Option<PregameTeam>,
    pub enemy_team: Option<PregameTeam>,
    pub is_ranked: bool,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct PregameTeam {
    #[serde(rename = "TeamID")]
    pub team_id: String,
    pub players: Vec<PregamePlayer>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct PregamePlayer {
    pub subject: String,
    #[serde(rename = "CharacterID")]
    pub character_id: String,
    pub character_selection_state: String,
    pub competitive_tier: u64,
    pub player_identity: PregamePlayerIdentity,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct PregamePlayerIdentity {
    pub account_level: u32,
    pub incognito: bool,
    pub hide_account_level: bool,
}

// party data structs (GLZ server)
// #[derive(Deserialize, Debug, Clone, Default)]
// #[serde(rename_all = "PascalCase")]
// pub struct PartyData {
//     pub subject: String,
//     #[serde(rename = "CurrentPartyID")]
//     pub current_party_id: String,
// }

// player name struct (pd name service)
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct PlayerNameEntry {
    pub subject: String,
    pub game_name: String,
    pub tag_line: String,
}

// valorant-api struct 
// agents
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct AgentsResponse {
    pub data: Vec<AgentEntry>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct AgentEntry {
    pub uuid: String,
    pub display_name: String,
    pub display_icon: Option<String>,
}

// ranks
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RanksResponse {
    pub data: RankData,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct RankData {
    pub tiers: Vec<RankTiers>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RankTiers {
    pub tier: u64,
    pub tier_name: String,
    pub small_icon: Option<String>,
}

// competitive updates structs (PD server)
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "PascalCase")]
pub struct CompUpdatesResponse {
    pub subject: String,
    pub matches: Vec<CompMatches>,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "PascalCase")]
pub struct CompMatches {
    #[serde(rename = "MatchID")]
    pub match_id: String,
    pub tier_after_update: u64,
    pub ranked_rating_after_update: u16,
    pub ranked_rating_earned: i16,
}

// player mmr structs 
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "PascalCase")]
pub struct PlayerMMRResponse {
    pub subject: String,
    pub queue_skills: QueueSkillsType,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "PascalCase")]
pub struct QueueSkillsType {
    #[serde(rename = "competitive")]
    pub competitive: SeasonalInfo,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "PascalCase")]
pub struct SeasonalInfo {
    #[serde(rename = "SeasonalInfoBySeasonID")]
    pub seasonal_info_by_season_id: serde_json::Value, //must be like this cuz they made it stupid
}

// match details
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct MatchDetailsResponse {
    pub players: Vec<MatchDetailsPlayers>,
    pub teams: Vec<MatchDetailsTeams>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct MatchDetailsPlayers {
    pub subject: String,
    pub team_id: String,
    pub party_id: String,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct MatchDetailsTeams {
    pub team_id: String,
    pub won: bool,
}

