use std::collections::{HashMap, VecDeque};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub const CHALLENGE_TTL_SECS: u64 = 300;
pub const CLEARANCE_TTL_SECS: u64 = 90;
pub const DEFAULT_MAX_MOVES: u64 = 60;
pub const DEFAULT_MAX_INVALID_ATTEMPTS: u32 = 5;
pub const VARIANT_COUNT: u8 = 8;
pub const MAX_STATE_BYTES: usize = 16 * 1024;
pub const MAX_SCOPE_PATTERNS: usize = 32;
pub const MAX_SCOPE_LEN: usize = 128;
pub const MAX_EXEMPT_EXTENSIONS: usize = 64;
pub const MAX_EXEMPT_EXTENSION_LEN: usize = 16;
pub const MAX_EXEMPT_PATHS: usize = 32;
pub const MAX_CLEARANCE_TOKEN_LEN: usize = 2048;
pub const CLEARANCE_KEY_ID: &str = "clearance-v1";
pub const MAX_CLEARANCE_TTL_SECS: i64 = 120;

const EXPLORATION_ALLOWANCE: u64 = 16;
const TWIST_VARIANT: u8 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Difficulty {
    Easy,
    Standard,
}

impl Difficulty {
    pub fn dimensions(self) -> (u16, u16) {
        match self {
            Self::Easy => (11, 7),
            Self::Standard => (15, 9),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Easy => "easy",
            Self::Standard => "standard",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Twist {
    None,
    RuneGate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChallengeTrigger {
    Managed,
    Always,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeRule {
    pub trigger: ChallengeTrigger,
    pub paths: Vec<String>,
    #[serde(default)]
    pub risk_threshold: Option<f64>,
}

impl ChallengeRule {
    pub fn validate(&self) -> Result<(), String> {
        if self.paths.is_empty() {
            return Err("challenge.paths must contain at least one path pattern".into());
        }
        if self.paths.len() > MAX_SCOPE_PATTERNS {
            return Err(format!(
                "challenge.paths must contain at most {MAX_SCOPE_PATTERNS} patterns"
            ));
        }
        for path in &self.paths {
            validate_scope_pattern(path)?;
        }
        if let Some(threshold) = self.risk_threshold {
            if !threshold.is_finite() || !(0.0..=1.0).contains(&threshold) {
                return Err("challenge.risk_threshold must be between 0 and 1".into());
            }
        }
        Ok(())
    }

    /// First configured path pattern that matches the request path.
    pub fn matched_scope(&self, request_path: &str) -> Option<&str> {
        self.paths
            .iter()
            .find(|pattern| path_matches(pattern, request_path))
            .map(String::as_str)
    }
}

/// Validate a safe route-scope pattern: absolute path, bounded length, ASCII
/// characters and `*` wildcard only.
pub fn validate_scope_pattern(pattern: &str) -> Result<(), String> {
    if pattern.is_empty() || pattern.len() > MAX_SCOPE_LEN {
        return Err(format!(
            "route scope must be 1..={MAX_SCOPE_LEN} characters"
        ));
    }
    if !pattern.starts_with('/') {
        return Err("route scope must start with '/'".into());
    }
    if pattern.contains("..") || pattern.contains("**") {
        return Err("route scope contains an unsupported wildcard sequence".into());
    }
    if !pattern
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b'~' | b'*'))
    {
        return Err("route scope contains unsupported characters".into());
    }
    Ok(())
}

/// Canonicalize a request path for policy matching and upstream forwarding.
/// Query strings and fragments are ignored; percent-encoded bytes are decoded,
/// backslashes become separators, duplicate separators collapse, and `.`/`..`
/// segments resolve with a trailing slash preserved for directory paths.
pub fn canonicalize_request_path(request_path: &str) -> Result<String, String> {
    let raw = request_path
        .split(['?', '#'])
        .next()
        .unwrap_or(request_path);
    if !raw.starts_with('/') {
        return Err("request path must start with '/'".into());
    }
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_digit(bytes[i + 1]), hex_digit(bytes[i + 2])) {
                let byte = (hi << 4) | lo;
                decoded.push(if byte == b'\\' { b'/' } else { byte });
                i += 3;
                continue;
            }
        }
        decoded.push(if bytes[i] == b'\\' { b'/' } else { bytes[i] });
        i += 1;
    }
    let mut stack: Vec<&[u8]> = Vec::new();
    let mut trailing_slash = false;
    for segment in decoded.split(|&b| b == b'/') {
        match segment {
            b"" => {}
            b"." => trailing_slash = true,
            b".." => {
                stack.pop();
                trailing_slash = true;
            }
            _ => {
                stack.push(segment);
                trailing_slash = false;
            }
        }
    }
    if decoded.ends_with(b"/") {
        trailing_slash = true;
    }
    let mut out = String::with_capacity(decoded.len() + 1);
    out.push('/');
    for (index, segment) in stack.iter().enumerate() {
        if index > 0 {
            out.push('/');
        }
        encode_path_segment(segment, &mut out);
    }
    if trailing_slash && !stack.is_empty() {
        out.push('/');
    }
    Ok(out)
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn encode_path_segment(segment: &[u8], out: &mut String) {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for &byte in segment {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'.'
                    | b'_'
                    | b'~'
                    | b'!'
                    | b'$'
                    | b'&'
                    | b'\''
                    | b'('
                    | b')'
                    | b'*'
                    | b'+'
                    | b','
                    | b';'
                    | b'='
                    | b':'
                    | b'@'
            )
        {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(HEX[(byte >> 4) as usize] as char);
            out.push(HEX[(byte & 0x0f) as usize] as char);
        }
    }
}

/// Match an absolute request path against a route-scope pattern after
/// canonicalizing it. `*` matches any sequence of characters, matching is ASCII
/// case-insensitive, and query strings are ignored. A trailing `/*` wildcard
/// also matches the bare prefix itself (`/protected/*` matches `/protected`,
/// `/protected/`, and `/protected/dashboard`).
pub fn path_matches(pattern: &str, request_path: &str) -> bool {
    if validate_scope_pattern(pattern).is_err() {
        return false;
    }
    let Ok(path) = canonicalize_request_path(request_path) else {
        return false;
    };
    scope_matches_canonical(pattern, &path)
}

fn scope_matches_canonical(pattern: &str, canonical_path: &str) -> bool {
    glob_match(pattern.as_bytes(), canonical_path.as_bytes())
        || pattern
            .strip_suffix("/*")
            .is_some_and(|base| base.eq_ignore_ascii_case(canonical_path))
}

/// Bounded, deployment-level challenge bypass policy for static/runtime
/// assets. The challenge API itself is always served separately and never
/// controlled by this list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeExemptions {
    #[serde(default = "default_exempt_extensions")]
    pub extensions: Vec<String>,
    #[serde(default = "default_exempt_paths")]
    pub paths: Vec<String>,
}

impl Default for ChallengeExemptions {
    fn default() -> Self {
        Self {
            extensions: default_exempt_extensions(),
            paths: default_exempt_paths(),
        }
    }
}

fn default_exempt_extensions() -> Vec<String> {
    [
        "css", "js", "mjs", "map", "png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "ico",
        "woff", "woff2", "ttf", "otf", "eot", "mp4", "webm",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect()
}

fn default_exempt_paths() -> Vec<String> {
    vec![
        "/favicon.ico".to_owned(),
        "/.well-known/acme-challenge/*".to_owned(),
    ]
}

impl ChallengeExemptions {
    pub fn validate(&self) -> Result<(), String> {
        if self.extensions.len() > MAX_EXEMPT_EXTENSIONS {
            return Err(format!(
                "challenge_exemptions.extensions must contain at most {MAX_EXEMPT_EXTENSIONS} entries"
            ));
        }
        let mut seen_extensions = std::collections::HashSet::new();
        for extension in &self.extensions {
            if extension.is_empty() || extension.len() > MAX_EXEMPT_EXTENSION_LEN {
                return Err(format!(
                    "challenge_exemptions extension must be 1..={MAX_EXEMPT_EXTENSION_LEN} characters"
                ));
            }
            if !extension
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'+' | b'-'))
            {
                return Err(format!(
                    "challenge_exemptions extension '{extension}' must be lowercase ASCII letters, digits, '+' or '-'"
                ));
            }
            if !seen_extensions.insert(extension.as_str()) {
                return Err(format!(
                    "challenge_exemptions extension '{extension}' is duplicated"
                ));
            }
        }
        if self.paths.len() > MAX_EXEMPT_PATHS {
            return Err(format!(
                "challenge_exemptions.paths must contain at most {MAX_EXEMPT_PATHS} entries"
            ));
        }
        let mut seen_paths = std::collections::HashSet::new();
        for path in &self.paths {
            validate_scope_pattern(path)
                .map_err(|e| format!("invalid challenge_exemptions path '{path}': {e}"))?;
            if !seen_paths.insert(path.as_str()) {
                return Err(format!("challenge_exemptions path '{path}' is duplicated"));
            }
        }
        Ok(())
    }

    pub fn matches(&self, request_path: &str) -> bool {
        let Ok(path) = canonicalize_request_path(request_path) else {
            return false;
        };
        self.matches_canonical(&path)
    }

    pub fn matches_canonical(&self, canonical_path: &str) -> bool {
        if self
            .paths
            .iter()
            .any(|pattern| scope_matches_canonical(pattern, canonical_path))
        {
            return true;
        }
        let segment = canonical_path.rsplit('/').next().unwrap_or(canonical_path);
        let Some((_, extension)) = segment.rsplit_once('.') else {
            return false;
        };
        self.extensions
            .iter()
            .any(|candidate| candidate.eq_ignore_ascii_case(extension))
    }
}

fn glob_match(pattern: &[u8], text: &[u8]) -> bool {
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_match = 0usize;
    while ti < text.len() {
        if pi < pattern.len() && pattern[pi] == b'*' {
            star = Some(pi);
            pi += 1;
            star_match = ti;
        } else if pi < pattern.len() && pattern[pi].eq_ignore_ascii_case(&text[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some(star_index) = star {
            pi = star_index + 1;
            star_match += 1;
            ti = star_match;
        } else {
            return false;
        }
    }
    while pi < pattern.len() && pattern[pi] == b'*' {
        pi += 1;
    }
    pi == pattern.len()
}

pub fn is_challenge_api_path(path: &str) -> bool {
    let Ok(path) = canonicalize_request_path(path) else {
        return false;
    };
    path == "/api/v1/challenge" || path.starts_with("/api/v1/challenge/")
}

/// Default static/runtime exemption check. Production callers use the
/// deployment-configured [`ChallengeExemptions`] from config or snapshot.
pub fn is_static_asset_path(path: &str) -> bool {
    ChallengeExemptions::default().matches(path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Point {
    pub x: u16,
    pub y: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Direction {
    N,
    S,
    E,
    W,
}

impl Direction {
    fn delta(self) -> (i32, i32) {
        match self {
            Self::N => (0, -1),
            Self::S => (0, 1),
            Self::E => (1, 0),
            Self::W => (-1, 0),
        }
    }

    pub fn from_points(from: Point, to: Point) -> Option<Self> {
        match (to.x as i32 - from.x as i32, to.y as i32 - from.y as i32) {
            (0, -1) => Some(Self::N),
            (0, 1) => Some(Self::S),
            (1, 0) => Some(Self::E),
            (-1, 0) => Some(Self::W),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    pub width: u16,
    pub height: u16,
    pub cells: String,
    pub entry: Point,
    pub exit: Point,
    pub rune: Option<Point>,
    pub twist: Twist,
    pub variant: u8,
}

impl Layout {
    pub fn validate(&self) -> Result<(), String> {
        if !(5..=31).contains(&self.width) || !(5..=21).contains(&self.height) {
            return Err("layout dimensions are out of bounds".into());
        }
        let expected = self.width as usize * self.height as usize;
        if self.cells.len() != expected {
            return Err("layout cell count does not match dimensions".into());
        }
        if self.cells.len() > 31 * 21 {
            return Err("layout is too large".into());
        }
        if !self
            .cells
            .bytes()
            .all(|b| matches!(b, b'#' | b'.' | b'E' | b'R'))
        {
            return Err("layout contains unsupported cells".into());
        }
        if !self.in_bounds(self.entry) || self.cell(self.entry) == '#' {
            return Err("layout entry is invalid".into());
        }
        if !self.in_bounds(self.exit) || self.cell(self.exit) != 'E' {
            return Err("layout exit is invalid".into());
        }
        if self.twist == Twist::RuneGate && self.rune.is_none() {
            return Err("rune gate layout is missing a rune".into());
        }
        Ok(())
    }

    pub fn in_bounds(&self, point: Point) -> bool {
        point.x < self.width && point.y < self.height
    }

    fn index(&self, point: Point) -> usize {
        point.y as usize * self.width as usize + point.x as usize
    }

    pub fn cell(&self, point: Point) -> char {
        self.cells
            .as_bytes()
            .get(self.index(point))
            .map(|b| *b as char)
            .unwrap_or('#')
    }

    fn bfs_distances(&self, start: Point) -> Vec<Option<u32>> {
        let mut dist = vec![None; self.width as usize * self.height as usize];
        if !self.in_bounds(start) || self.cell(start) == '#' {
            return dist;
        }
        let mut queue = VecDeque::new();
        dist[self.index(start)] = Some(0);
        queue.push_back(start);
        while let Some(point) = queue.pop_front() {
            let next_dist = dist[self.index(point)].unwrap_or(0) + 1;
            for direction in [Direction::N, Direction::S, Direction::E, Direction::W] {
                let (dx, dy) = direction.delta();
                let nx = point.x as i32 + dx;
                let ny = point.y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= self.width as i32 || ny >= self.height as i32 {
                    continue;
                }
                let candidate = Point {
                    x: nx as u16,
                    y: ny as u16,
                };
                if self.cell(candidate) == '#' {
                    continue;
                }
                let index = self.index(candidate);
                if dist[index].is_none() {
                    dist[index] = Some(next_dist);
                    queue.push_back(candidate);
                }
            }
        }
        dist
    }

    fn shortest_path(&self, start: Point, goal: Point) -> Option<Vec<Point>> {
        if start == goal {
            return Some(vec![start]);
        }
        let mut previous: Vec<Option<Point>> =
            vec![None; self.width as usize * self.height as usize];
        let mut seen = vec![false; previous.len()];
        let mut queue = VecDeque::new();
        seen[self.index(start)] = true;
        queue.push_back(start);
        while let Some(point) = queue.pop_front() {
            for direction in [Direction::N, Direction::S, Direction::E, Direction::W] {
                let (dx, dy) = direction.delta();
                let nx = point.x as i32 + dx;
                let ny = point.y as i32 + dy;
                if nx < 0 || ny < 0 || nx >= self.width as i32 || ny >= self.height as i32 {
                    continue;
                }
                let candidate = Point {
                    x: nx as u16,
                    y: ny as u16,
                };
                if self.cell(candidate) == '#' || seen[self.index(candidate)] {
                    continue;
                }
                seen[self.index(candidate)] = true;
                previous[self.index(candidate)] = Some(point);
                if candidate == goal {
                    let mut path = vec![goal];
                    let mut current = goal;
                    while current != start {
                        let prior = previous[self.index(current)]?;
                        path.push(prior);
                        current = prior;
                    }
                    path.reverse();
                    return Some(path);
                }
                queue.push_back(candidate);
            }
        }
        None
    }

    fn route_for_solution(&self) -> Option<Vec<Point>> {
        if self.twist == Twist::RuneGate {
            let rune = self.rune?;
            let first = self.shortest_path(self.entry, rune)?;
            let second = self.shortest_path(rune, self.exit)?;
            let mut route = first;
            route.extend(second.into_iter().skip(1));
            Some(route)
        } else {
            self.shortest_path(self.entry, self.exit)
        }
    }

    pub fn shortest_required_steps(&self) -> Option<usize> {
        self.route_for_solution()
            .map(|route| route.len().saturating_sub(1))
    }

    pub fn solution_directions(&self) -> Vec<Direction> {
        let Some(route) = self.route_for_solution() else {
            return Vec::new();
        };
        route
            .windows(2)
            .filter_map(|pair| Direction::from_points(pair[0], pair[1]))
            .collect()
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: [u8; 32], variant: u8, attempt: u32) -> Self {
        let mut state = 0x9e37_79b9_7f4a_7c15u64 ^ (variant as u64) << 8 ^ attempt as u64;
        for offset in (0..seed.len()).step_by(8) {
            let value = u64::from_le_bytes(
                seed[offset..offset + 8]
                    .try_into()
                    .expect("8-byte seed chunk"),
            );
            state = state.rotate_left(13).wrapping_add(value);
            state ^= state >> 29;
        }
        Self(state)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn range(&mut self, upper: usize) -> usize {
        if upper <= 1 {
            return 0;
        }
        (self.next_u64() % upper as u64) as usize
    }
}

pub fn generate_layout(seed: [u8; 32], difficulty: Difficulty, variant: Option<u8>) -> Layout {
    generate_layout_with_move_limit(seed, difficulty, variant, DEFAULT_MAX_MOVES)
}

/// Generate a solvable layout whose shortest required route fits inside
/// `max_moves`, leaving room for exploration. Variant 7 uses the rune-gate
/// twist; the other seven variants vary maze topology.
pub fn generate_layout_with_move_limit(
    seed: [u8; 32],
    difficulty: Difficulty,
    variant: Option<u8>,
    max_moves: u64,
) -> Layout {
    let variant = variant
        .map(|value| value % VARIANT_COUNT)
        .unwrap_or(seed[0] % VARIANT_COUNT);
    let (width, height) = difficulty.dimensions();
    let target = max_moves.saturating_sub(EXPLORATION_ALLOWANCE).max(8) as usize;
    let twist = if variant == TWIST_VARIANT {
        Twist::RuneGate
    } else {
        Twist::None
    };

    for attempt in 0..32u32 {
        let mut rng = SplitMix64::new(seed, variant, attempt);
        let mut cells = if variant >= 4 {
            generate_prim(width, height, &mut rng)
        } else {
            generate_dfs(width, height, variant, &mut rng)
        };
        if variant == TWIST_VARIANT {
            braid_walls(width, height, &mut cells, &mut rng);
        }
        if let Some(layout) = finalize_layout(width, height, cells, variant, twist, target) {
            return layout;
        }
    }

    fallback_corridor_layout(width, height, variant, twist)
}

fn generate_dfs(width: u16, height: u16, variant: u8, rng: &mut SplitMix64) -> Vec<u8> {
    let mut cells = vec![b'#'; width as usize * height as usize];
    let mut seen = vec![false; width as usize * height as usize];
    let start = (1u16, 1u16);
    let stack = vec![start];
    seen[index2(width, start)] = true;
    cells[index2(width, start)] = b'.';
    let mut stack = stack;

    const BASE_DIRS: [(i32, i32); 4] = [(0, -2), (2, 0), (0, 2), (-2, 0)];
    while let Some(&(x, y)) = stack.last() {
        let mut dirs = BASE_DIRS;
        let offset = (variant as usize) % 4;
        dirs.rotate_left(offset);
        // Fisher-Yates shuffle for deterministic but variant-different topology.
        for i in (1..dirs.len()).rev() {
            let j = rng.range(i + 1);
            dirs.swap(i, j);
        }
        let mut advanced = false;
        for (dx, dy) in dirs {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            if nx < 1 || ny < 1 || nx >= width as i32 || ny >= height as i32 {
                continue;
            }
            let (nx, ny) = (nx as u16, ny as u16);
            let target = (nx, ny);
            if seen[index2(width, target)] {
                continue;
            }
            let wall = ((x as i32 + dx / 2) as u16, (y as i32 + dy / 2) as u16);
            cells[index2(width, wall)] = b'.';
            cells[index2(width, target)] = b'.';
            seen[index2(width, target)] = true;
            stack.push(target);
            advanced = true;
            break;
        }
        if !advanced {
            stack.pop();
        }
    }
    cells
}

fn generate_prim(width: u16, height: u16, rng: &mut SplitMix64) -> Vec<u8> {
    let mut cells = vec![b'#'; width as usize * height as usize];
    let start = (1u16, 1u16);
    cells[index2(width, start)] = b'.';
    let mut seen = vec![false; width as usize * height as usize];
    seen[index2(width, start)] = true;
    let mut frontier: Vec<(u16, u16, u16, u16)> = Vec::new();
    push_frontier(width, height, start, &seen, &mut frontier);
    while !frontier.is_empty() {
        let index = rng.range(frontier.len());
        let (x, y, nx, ny) = frontier.swap_remove(index);
        if seen[index2(width, (nx, ny))] {
            continue;
        }
        seen[index2(width, (nx, ny))] = true;
        cells[index2(width, (x, y))] = b'.';
        cells[index2(width, (nx, ny))] = b'.';
        push_frontier(width, height, (nx, ny), &seen, &mut frontier);
    }
    cells
}

fn push_frontier(
    width: u16,
    height: u16,
    (x, y): (u16, u16),
    seen: &[bool],
    frontier: &mut Vec<(u16, u16, u16, u16)>,
) {
    for (dx, dy) in [(0i32, -2i32), (2, 0), (0, 2), (-2, 0)] {
        let nx = x as i32 + dx;
        let ny = y as i32 + dy;
        if nx < 1 || ny < 1 || nx >= width as i32 || ny >= height as i32 {
            continue;
        }
        let target = (nx as u16, ny as u16);
        if seen[index2(width, target)] {
            continue;
        }
        frontier.push((
            (x as i32 + dx / 2) as u16,
            (y as i32 + dy / 2) as u16,
            target.0,
            target.1,
        ));
    }
}

fn braid_walls(width: u16, height: u16, cells: &mut [u8], rng: &mut SplitMix64) {
    for y in 1..height.saturating_sub(1) {
        for x in 1..width.saturating_sub(1) {
            if x % 2 == 0 || y % 2 == 0 {
                let horizontal = x > 1 && x + 1 < width && y % 2 == 1 && x % 2 == 0;
                let vertical = y > 1 && y + 1 < height && x % 2 == 1 && y % 2 == 0;
                if horizontal || vertical {
                    let idx = y as usize * width as usize + x as usize;
                    if cells[idx] == b'#' && rng.range(6) == 0 {
                        cells[idx] = b'.';
                    }
                }
            }
        }
    }
}

fn finalize_layout(
    width: u16,
    height: u16,
    mut cells: Vec<u8>,
    variant: u8,
    twist: Twist,
    target_path: usize,
) -> Option<Layout> {
    cells[index2(width, (1, 1))] = b'.';
    let probe = Layout {
        width,
        height,
        cells: String::from_utf8(cells.clone()).ok()?,
        entry: Point { x: 1, y: 1 },
        exit: Point { x: 1, y: 1 },
        rune: None,
        twist: Twist::None,
        variant,
    };
    let distances = probe.bfs_distances(probe.entry);
    let mut exit = probe.entry;
    let mut best = 0u32;
    for y in (1..height - 1).step_by(2) {
        for x in (1..width - 1).step_by(2) {
            let point = Point { x, y };
            if let Some(distance) = distances[probe.index(point)] {
                if distance >= best && probe.cell(point) != b'#' as char {
                    best = distance;
                    exit = point;
                }
            }
        }
    }
    if exit == probe.entry || best == 0 {
        return None;
    }
    cells[index2(width, (exit.x, exit.y))] = b'E';

    let rune = if twist == Twist::RuneGate {
        let probe = Layout {
            width,
            height,
            cells: String::from_utf8(cells.clone()).ok()?,
            entry: Point { x: 1, y: 1 },
            exit,
            rune: None,
            twist: Twist::None,
            variant,
        };
        let path = probe.shortest_path(probe.entry, exit)?;
        if path.len() < 3 {
            return None;
        }
        let midpoint = path[path.len() / 2];
        if midpoint == probe.entry || midpoint == exit {
            return None;
        }
        cells[index2(width, (midpoint.x, midpoint.y))] = b'R';
        Some(midpoint)
    } else {
        None
    };

    let layout = Layout {
        width,
        height,
        cells: String::from_utf8(cells).ok()?,
        entry: Point { x: 1, y: 1 },
        exit,
        rune,
        twist,
        variant,
    };
    layout.validate().ok()?;
    let required = layout.shortest_required_steps()?;
    if required == 0 || required > target_path {
        return None;
    }
    Some(layout)
}

fn fallback_corridor_layout(width: u16, height: u16, variant: u8, twist: Twist) -> Layout {
    let mut cells = vec![b'#'; width as usize * height as usize];
    let exit = Point {
        x: width - 2,
        y: height - 2,
    };
    for x in 1..=exit.x {
        cells[index2(width, (x, 1))] = b'.';
    }
    for y in 1..=exit.y {
        cells[index2(width, (exit.x, y))] = b'.';
    }
    cells[index2(width, (exit.x, exit.y))] = b'E';
    let rune = if twist == Twist::RuneGate {
        let point = Point {
            x: exit.x,
            y: 1 + (exit.y - 1) / 2,
        };
        cells[index2(width, (point.x, point.y))] = b'R';
        Some(point)
    } else {
        None
    };
    let layout = Layout {
        width,
        height,
        cells: String::from_utf8(cells).expect("ASCII maze"),
        entry: Point { x: 1, y: 1 },
        exit,
        rune,
        twist,
        variant,
    };
    debug_assert!(layout.validate().is_ok());
    debug_assert!(layout.shortest_required_steps().is_some());
    layout
}

fn index2(width: u16, (x, y): (u16, u16)) -> usize {
    y as usize * width as usize + x as usize
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveOutcome {
    Moved,
    Blocked,
    GateLocked,
    RuneCollected,
    Completed,
}

impl MoveOutcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Moved => "moved",
            Self::Blocked => "blocked",
            Self::GateLocked => "gate_locked",
            Self::RuneCollected => "rune_collected",
            Self::Completed => "completed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KnownCell {
    pub x: u16,
    pub y: u16,
    pub kind: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    pub position: Point,
    pub width: u16,
    pub height: u16,
    pub known: Vec<KnownCell>,
    pub exit_visible: bool,
    pub rune_visible: bool,
    pub rune_collected: bool,
    pub gate_locked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengeState {
    pub version: u8,
    pub layout: Layout,
    pub player: Point,
    pub discovered: Vec<u8>,
    pub rune_collected: bool,
    pub moves_used: u64,
    pub invalid_attempts: u32,
    pub last_seq: u64,
    pub scope: String,
}

impl ChallengeState {
    pub fn new(layout: Layout, scope: String) -> Self {
        let mut state = Self {
            version: 1,
            discovered: vec![0; layout.width as usize * layout.height as usize],
            player: layout.entry,
            layout,
            rune_collected: false,
            moves_used: 0,
            invalid_attempts: 0,
            last_seq: 0,
            scope,
        };
        state.discover_around(state.player);
        state
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err("unsupported challenge state version".into());
        }
        self.layout.validate()?;
        validate_scope_pattern(&self.scope)?;
        if !self.layout.in_bounds(self.player) || self.layout.cell(self.player) == '#' {
            return Err("challenge player position is invalid".into());
        }
        let expected = self.layout.width as usize * self.layout.height as usize;
        if self.discovered.len() != expected || self.discovered.iter().any(|value| *value > 1) {
            return Err("challenge discovered map is invalid".into());
        }
        Ok(())
    }

    pub fn state_size(&self) -> Result<usize, String> {
        serde_json::to_vec(self)
            .map(|bytes| bytes.len())
            .map_err(|e| format!("challenge state serialization failed: {e}"))
    }

    fn index(&self, point: Point) -> usize {
        point.y as usize * self.layout.width as usize + point.x as usize
    }

    fn discover_around(&mut self, point: Point) {
        self.discover(point);
        for direction in [Direction::N, Direction::S, Direction::E, Direction::W] {
            let (dx, dy) = direction.delta();
            let nx = point.x as i32 + dx;
            let ny = point.y as i32 + dy;
            if nx < 0 || ny < 0 || nx >= self.layout.width as i32 || ny >= self.layout.height as i32
            {
                continue;
            }
            self.discover(Point {
                x: nx as u16,
                y: ny as u16,
            });
        }
    }

    fn discover(&mut self, point: Point) {
        if self.layout.in_bounds(point) {
            let index = self.index(point);
            self.discovered[index] = 1;
        }
    }

    pub fn observation(&self) -> Observation {
        let mut known = Vec::new();
        for y in 0..self.layout.height {
            for x in 0..self.layout.width {
                let point = Point { x, y };
                if self.discovered[self.index(point)] == 0 {
                    continue;
                }
                let kind = match self.layout.cell(point) {
                    '#' => "wall",
                    'E' => "exit",
                    'R' if !self.rune_collected => "rune",
                    _ => "floor",
                };
                known.push(KnownCell {
                    x,
                    y,
                    kind: kind.to_owned(),
                });
            }
        }
        let exit_visible = self.discovered[self.index(self.layout.exit)] == 1;
        let rune_visible = self
            .layout
            .rune
            .map(|rune| self.discovered[self.index(rune)] == 1)
            .unwrap_or(false);
        Observation {
            position: self.player,
            width: self.layout.width,
            height: self.layout.height,
            known,
            exit_visible,
            rune_visible,
            rune_collected: self.rune_collected,
            gate_locked: self.layout.twist == Twist::RuneGate && !self.rune_collected,
        }
    }

    /// Apply one server-side transition. Callers enforce TTL, sequence,
    /// binding, move budget and invalid-attempt budget before calling this.
    pub fn apply_move(&mut self, direction: Direction) -> MoveOutcome {
        let (dx, dy) = direction.delta();
        let nx = self.player.x as i32 + dx;
        let ny = self.player.y as i32 + dy;
        let blocked = || MoveOutcome::Blocked;
        if nx < 0 || ny < 0 || nx >= self.layout.width as i32 || ny >= self.layout.height as i32 {
            self.invalid_attempts = self.invalid_attempts.saturating_add(1);
            return blocked();
        }
        let target = Point {
            x: nx as u16,
            y: ny as u16,
        };
        let cell = self.layout.cell(target);
        if cell == '#' {
            self.invalid_attempts = self.invalid_attempts.saturating_add(1);
            return MoveOutcome::Blocked;
        }
        if cell == 'E' && self.layout.twist == Twist::RuneGate && !self.rune_collected {
            self.invalid_attempts = self.invalid_attempts.saturating_add(1);
            return MoveOutcome::GateLocked;
        }
        self.player = target;
        self.moves_used = self.moves_used.saturating_add(1);
        let outcome = if cell == 'R' && !self.rune_collected {
            self.rune_collected = true;
            MoveOutcome::RuneCollected
        } else if cell == 'E' {
            MoveOutcome::Completed
        } else {
            MoveOutcome::Moved
        };
        self.discover_around(target);
        outcome
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn hash_binding_token(token: &str) -> String {
    sha256_hex(token.as_bytes())
}

pub fn derive_clearance_seed(master_key: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(b"lieshees:clearance-ed25519:v1:");
    hasher.update(master_key);
    hasher.finalize().into()
}

pub fn clearance_key_id() -> &'static str {
    CLEARANCE_KEY_ID
}

pub fn clearance_public_key_b64(seed: &[u8; 32]) -> String {
    let signing = SigningKey::from_bytes(seed);
    URL_SAFE_NO_PAD.encode(signing.verifying_key().to_bytes())
}

pub(crate) fn parse_clearance_public_key(encoded: &str) -> Result<VerifyingKey, ClearanceError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(encoded.trim())
        .map_err(|_| ClearanceError::InvalidPublicKey)?;
    let key_bytes: [u8; 32] = bytes
        .try_into()
        .map_err(|_| ClearanceError::InvalidPublicKey)?;
    VerifyingKey::from_bytes(&key_bytes).map_err(|_| ClearanceError::InvalidPublicKey)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClearanceClaims {
    pub v: u8,
    pub kid: String,
    pub host: String,
    pub scope: String,
    pub binding_hash: String,
    pub challenge_id_hash: String,
    pub iat: i64,
    pub exp: i64,
    pub nonce: String,
}

pub fn sign_clearance(seed: &[u8; 32], claims: &ClearanceClaims) -> Result<String, ClearanceError> {
    if claims.v != 1
        || claims.kid != CLEARANCE_KEY_ID
        || claims.exp <= claims.iat
        || claims.binding_hash.len() != 64
        || claims.challenge_id_hash.len() != 64
        || claims.nonce.is_empty()
        || claims.nonce.len() > 128
    {
        return Err(ClearanceError::InvalidClaims);
    }
    validate_scope_pattern(&claims.scope).map_err(|_| ClearanceError::InvalidClaims)?;
    let payload = serde_json::to_vec(claims).map_err(|_| ClearanceError::InvalidClaims)?;
    let signing = SigningKey::from_bytes(seed);
    let signature = signing.sign(&payload);
    Ok(format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(payload),
        URL_SAFE_NO_PAD.encode(signature.to_bytes())
    ))
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ClearanceError {
    #[error("invalid clearance token format")]
    InvalidFormat,
    #[error("unknown clearance key id")]
    UnknownKey,
    #[error("invalid clearance signature")]
    InvalidSignature,
    #[error("invalid clearance claims")]
    InvalidClaims,
    #[error("clearance token expired")]
    Expired,
    #[error("clearance token not yet valid")]
    NotYetValid,
    #[error("clearance token host mismatch")]
    WrongHost,
    #[error("clearance token scope mismatch")]
    ScopeMismatch,
    #[error("clearance binding mismatch")]
    BindingMismatch,
    #[error("invalid clearance public key")]
    InvalidPublicKey,
}

pub fn verify_clearance(
    token: &str,
    keys: &HashMap<String, VerifyingKey>,
    expected_host: &str,
    request_path: &str,
    binding_token: Option<&str>,
    now_unix: i64,
) -> Result<ClearanceClaims, ClearanceError> {
    let claims = verify_clearance_signature(token, keys)?;
    validate_clearance_claims(
        &claims,
        expected_host,
        request_path,
        binding_token,
        now_unix,
    )?;
    Ok(claims)
}

pub fn verify_clearance_signature(
    token: &str,
    keys: &HashMap<String, VerifyingKey>,
) -> Result<ClearanceClaims, ClearanceError> {
    if token.is_empty() || token.len() > MAX_CLEARANCE_TOKEN_LEN {
        return Err(ClearanceError::InvalidFormat);
    }
    let (payload_encoded, signature_encoded) =
        token.split_once('.').ok_or(ClearanceError::InvalidFormat)?;
    if signature_encoded.contains('.') {
        return Err(ClearanceError::InvalidFormat);
    }
    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_encoded)
        .map_err(|_| ClearanceError::InvalidFormat)?;
    let signature_bytes = URL_SAFE_NO_PAD
        .decode(signature_encoded)
        .map_err(|_| ClearanceError::InvalidFormat)?;
    let claims: ClearanceClaims =
        serde_json::from_slice(&payload_bytes).map_err(|_| ClearanceError::InvalidClaims)?;
    if claims.v != 1 || claims.kid != CLEARANCE_KEY_ID {
        return Err(ClearanceError::InvalidClaims);
    }
    let key = keys.get(&claims.kid).ok_or(ClearanceError::UnknownKey)?;
    let signature =
        Signature::from_slice(&signature_bytes).map_err(|_| ClearanceError::InvalidSignature)?;
    key.verify_strict(&payload_bytes, &signature)
        .map_err(|_| ClearanceError::InvalidSignature)?;
    Ok(claims)
}

pub fn validate_clearance_claims(
    claims: &ClearanceClaims,
    expected_host: &str,
    request_path: &str,
    binding_token: Option<&str>,
    now_unix: i64,
) -> Result<(), ClearanceError> {
    if claims.v != 1
        || claims.kid != CLEARANCE_KEY_ID
        || claims.exp <= claims.iat
        || claims.exp - claims.iat > MAX_CLEARANCE_TTL_SECS + 30
        || claims.binding_hash.len() != 64
        || claims.challenge_id_hash.len() != 64
    {
        return Err(ClearanceError::InvalidClaims);
    }
    if claims.host != expected_host {
        return Err(ClearanceError::WrongHost);
    }
    if claims.exp <= now_unix {
        return Err(ClearanceError::Expired);
    }
    if claims.iat > now_unix + 60 {
        return Err(ClearanceError::NotYetValid);
    }
    if !path_matches(&claims.scope, request_path) {
        return Err(ClearanceError::ScopeMismatch);
    }
    let Some(binding) = binding_token.filter(|value| !value.is_empty()) else {
        return Err(ClearanceError::BindingMismatch);
    };
    if hash_binding_token(binding) != claims.binding_hash {
        return Err(ClearanceError::BindingMismatch);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout_from_rows(rows: &[&str], variant: u8, twist: Twist) -> Layout {
        let height = rows.len() as u16;
        let width = rows[0].len() as u16;
        let cells: String = rows.concat();
        let mut exit = Point { x: 0, y: 0 };
        let mut rune = None;
        for (y, row) in rows.iter().enumerate() {
            for (x, c) in row.chars().enumerate() {
                if c == 'E' {
                    exit = Point {
                        x: x as u16,
                        y: y as u16,
                    };
                }
                if c == 'R' {
                    rune = Some(Point {
                        x: x as u16,
                        y: y as u16,
                    });
                }
            }
        }
        Layout {
            width,
            height,
            cells,
            entry: Point { x: 1, y: 1 },
            exit,
            rune,
            twist,
            variant,
        }
    }

    const REFERENCE_EASY: &[&str] = &[
        "###########",
        "#...#.....#",
        "###.#.###.#",
        "#...#...#.#",
        "#.#####.#.#",
        "#.......#E#",
        "###########",
    ];
    const REFERENCE_STANDARD: &[&str] = &[
        "###########",
        "#.#...#...#",
        "#.#.#.#.#.#",
        "#...#...#.#",
        "#.#######.#",
        "#.......#E#",
        "###########",
    ];

    #[test]
    fn canonicalizes_request_paths_for_scope_matching() {
        for (raw, want) in [
            ("/./protected/dashboard", "/protected/dashboard"),
            ("/foo/../protected/dashboard", "/protected/dashboard"),
            ("/protected\\dashboard", "/protected/dashboard"),
            ("/%2e/protected/api/secret", "/protected/api/secret"),
            ("/../protected/api/secret", "/protected/api/secret"),
            ("/static/../protected/dashboard", "/protected/dashboard"),
            ("/static/%2e%2e/protected/dashboard", "/protected/dashboard"),
            (
                "/.well-known/../protected/dashboard",
                "/protected/dashboard",
            ),
            ("/login/../protected/dashboard", "/protected/dashboard"),
            ("/api/../protected/dashboard", "/protected/dashboard"),
            ("/protected%2Fapi%2Fsecret", "/protected/api/secret"),
            ("/%70rotected/dashboard", "/protected/dashboard"),
            ("//protected//dashboard", "/protected/dashboard"),
            ("/protected/dashboard/", "/protected/dashboard/"),
            ("/protected/a/..", "/protected/"),
            ("/protected/.", "/protected/"),
            ("/foo?x=/bar#z", "/foo"),
            ("/%252e/protected", "/%252e/protected"),
            ("/bad%ZZ", "/bad%25ZZ"),
        ] {
            assert_eq!(canonicalize_request_path(raw).unwrap(), want, "{raw}");
            assert_eq!(
                canonicalize_request_path(want).unwrap(),
                want,
                "idempotent {want}"
            );
        }
        assert!(canonicalize_request_path("relative").is_err());
        assert!(path_matches("/protected/*", "/./protected/dashboard"));
        assert!(path_matches("/protected/*", "/protected\\dashboard"));
        assert!(path_matches("/protected/*", "/%2e/protected/api/secret"));
        assert!(path_matches("/protected/*", "/protected%2fapi%2fsecret"));
        assert!(path_matches("/protected/*", "/PROTECTED/dashboard"));
        assert!(path_matches("/protected/*", "/protected/action?x=1"));
        assert!(path_matches("/protected/*", "/protected"));
        assert!(path_matches("/protected/*", "/protected/"));
        assert!(path_matches("/protected/*", "/PROTECTED"));
        assert!(!path_matches("/protected/*", "/protectedx"));
        assert!(!path_matches("/protected/*", "/protectedx/action"));
        assert!(is_static_asset_path("/static/./app.js"));
        assert!(is_static_asset_path("/foo/%2e%2e/static/app.js"));
        assert!(!is_static_asset_path("/static/../protected/dashboard"));
        assert!(is_challenge_api_path("/./api/v1/challenge/sessions"));
        assert!(is_challenge_api_path("/foo/../api/v1/challenge/sessions"));
        assert!(!is_challenge_api_path("/api/v1/challenge/../metrics"));
    }

    #[test]
    fn path_scopes_match_and_validate() {
        assert!(path_matches("/checkout/*", "/checkout/cart"));
        assert!(path_matches("/checkout/*", "/checkout/a/b"));
        assert!(path_matches("/login", "/login?next=/"));
        assert!(path_matches("/*", "/"));
        assert!(path_matches("/checkout/*", "/checkout"));
        assert!(path_matches("/checkout/*", "/checkout/"));
        assert!(path_matches("/checkout/*", "/checkout/cart"));
        assert!(!path_matches("/checkout/*", "/checkoutx"));
        assert!(!path_matches("/login", "/login2"));
        assert!(!path_matches("/checkout", "/checkout/"));
        for bad in [
            "",
            "relative",
            "/../x",
            "/has space",
            "/q?x",
            "/#hash",
            "/double**",
        ] {
            assert!(validate_scope_pattern(bad).is_err(), "accepted {bad:?}");
        }
        assert!(is_static_asset_path("/app.js"));
        assert!(is_static_asset_path("/img/logo.WEBP"));
        assert!(!is_static_asset_path("/checkout"));
        assert!(is_challenge_api_path("/api/v1/challenge/sessions"));
        assert!(!is_challenge_api_path("/checkout"));
    }

    #[test]
    fn challenge_exemptions_are_bounded_configurable_and_safe() {
        let defaults = ChallengeExemptions::default();
        defaults.validate().unwrap();
        assert!(defaults.matches("/app.js"));
        assert!(defaults.matches("/img/logo.WEBP"));
        assert!(defaults.matches("/favicon.ico"));
        assert!(defaults.matches("/.well-known/acme-challenge/token"));
        assert!(defaults.matches("/protected/dashboard.js"));
        assert!(!defaults.matches("/.well-known/apple-app-site-association"));
        assert!(!defaults.matches("/checkout"));

        let custom = ChallengeExemptions {
            extensions: vec!["css".into(), "svg+xml".into()],
            paths: vec!["/health".into(), "/assets/*".into()],
        };
        custom.validate().unwrap();
        assert!(custom.matches("/protected/app.css"));
        assert!(custom.matches("/protected/app.CSS"));
        assert!(!custom.matches("/protected/app.js"));
        assert!(!custom.matches("/protected/app.js?download=1"));
        assert!(custom.matches("/health?probe=1"));
        assert!(custom.matches("/assets/logo"));
        assert!(custom.matches("/assets/nested/file"));
        assert!(!custom.matches("/assetsx/logo"));
        assert!(!custom.matches("/protected/app.css/extra"));
        assert!(!custom.matches("/./protected%2fapp.js"));
        assert!(custom.matches("/./protected%2fapp.css"));

        let none = ChallengeExemptions {
            extensions: Vec::new(),
            paths: Vec::new(),
        };
        none.validate().unwrap();
        assert!(!none.matches("/app.js"));
        assert!(!none.matches("/favicon.ico"));

        for invalid in [
            ChallengeExemptions {
                extensions: vec![".js".into()],
                paths: Vec::new(),
            },
            ChallengeExemptions {
                extensions: vec!["JS".into()],
                paths: Vec::new(),
            },
            ChallengeExemptions {
                extensions: vec!["js".into(), "js".into()],
                paths: Vec::new(),
            },
            ChallengeExemptions {
                extensions: vec!["x".repeat(MAX_EXEMPT_EXTENSION_LEN + 1)],
                paths: Vec::new(),
            },
            ChallengeExemptions {
                extensions: (0..=MAX_EXEMPT_EXTENSIONS)
                    .map(|i| format!("e{i}"))
                    .collect(),
                paths: Vec::new(),
            },
            ChallengeExemptions {
                extensions: Vec::new(),
                paths: vec!["relative".into()],
            },
            ChallengeExemptions {
                extensions: Vec::new(),
                paths: vec!["/has space".into()],
            },
            ChallengeExemptions {
                extensions: Vec::new(),
                paths: vec!["/double**".into()],
            },
            ChallengeExemptions {
                extensions: Vec::new(),
                paths: vec!["/same".into(), "/same".into()],
            },
            ChallengeExemptions {
                extensions: Vec::new(),
                paths: (0..=MAX_EXEMPT_PATHS).map(|i| format!("/p{i}")).collect(),
            },
        ] {
            assert!(invalid.validate().is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn reference_layouts_have_expected_parity_transitions() {
        for rows in [REFERENCE_EASY, REFERENCE_STANDARD] {
            let layout = layout_from_rows(rows, 0, Twist::None);
            layout.validate().unwrap();
            let directions = layout.solution_directions();
            assert!(!directions.is_empty());
            let mut state = ChallengeState::new(layout.clone(), "/protected/*".into());
            assert_eq!(state.player, layout.entry);
            // The north neighbour is a wall in both reference vectors.
            assert_eq!(state.apply_move(Direction::N), MoveOutcome::Blocked);
            assert_eq!(state.invalid_attempts, 1);
            assert_eq!(state.player, layout.entry);
            assert_eq!(state.moves_used, 0);
            let mut solved = false;
            for direction in directions {
                let outcome = state.apply_move(direction);
                if outcome == MoveOutcome::Completed {
                    solved = true;
                    break;
                }
            }
            assert!(solved, "reference layout must complete");
            assert_eq!(state.player, layout.exit);
        }
    }

    #[test]
    fn fixed_seed_vectors_are_deterministic_and_cover_variants() {
        let seed = [7u8; 32];
        let first = generate_layout(seed, Difficulty::Standard, Some(0));
        let second = generate_layout(seed, Difficulty::Standard, Some(0));
        assert_eq!(first, second);
        let different_seed = generate_layout([8u8; 32], Difficulty::Standard, Some(0));
        assert_ne!(first, different_seed);
        for difficulty in [Difficulty::Easy, Difficulty::Standard] {
            for variant in 0..VARIANT_COUNT {
                let layout = generate_layout(seed, difficulty, Some(variant));
                layout.validate().unwrap();
                assert_eq!(layout.variant, variant);
                assert!(
                    layout.shortest_required_steps().unwrap() <= 44,
                    "{difficulty:?} v{variant} path too long"
                );
                let mut state = ChallengeState::new(layout.clone(), "/protected/*".into());
                let directions = layout.solution_directions();
                let mut outcomes = Vec::new();
                for direction in directions {
                    outcomes.push(state.apply_move(direction));
                }
                assert_eq!(outcomes.last(), Some(&MoveOutcome::Completed));
                if variant == TWIST_VARIANT {
                    assert_eq!(state.layout.twist, Twist::RuneGate);
                    assert!(outcomes.contains(&MoveOutcome::RuneCollected));
                }
            }
        }
        let auto = generate_layout(seed, Difficulty::Easy, None);
        assert_eq!(auto.variant, seed[0] % VARIANT_COUNT);
    }

    #[test]
    fn fixed_seed_vector_shape_is_pinned() {
        let layout = generate_layout([7u8; 32], Difficulty::Easy, Some(0));
        assert_eq!(layout.width, 11);
        assert_eq!(layout.height, 7);
        assert_eq!(layout.exit, Point { x: 1, y: 3 });
        assert_eq!(layout.shortest_required_steps(), Some(26));
        assert_eq!(
            layout.cells,
            "###########\
             #...#.....#\
             ###.###.#.#\
             #E#.....#.#\
             #.#######.#\
             #.........#\
             ###########"
        );
    }

    #[test]
    fn rune_gate_requires_rune_and_blocks_exit_first() {
        let rows = &["#######", "#..R.E#", "#######", "#######", "#######"];
        let layout = layout_from_rows(rows, TWIST_VARIANT, Twist::RuneGate);
        let mut state = ChallengeState::new(layout.clone(), "/gate".into());
        assert_eq!(state.apply_move(Direction::E), MoveOutcome::Moved);
        assert_eq!(state.apply_move(Direction::E), MoveOutcome::RuneCollected);
        assert!(state.rune_collected);
        assert_eq!(state.apply_move(Direction::E), MoveOutcome::Moved);
        assert_eq!(state.apply_move(Direction::E), MoveOutcome::Completed);

        // Force exit adjacent before rune in a separate tiny map.
        let gate_rows = &["#######", "#.E#R.#", "#######", "#######", "#######"];
        let gate_layout = layout_from_rows(gate_rows, TWIST_VARIANT, Twist::RuneGate);
        let mut gate = ChallengeState::new(gate_layout, "/gate".into());
        assert_eq!(gate.apply_move(Direction::E), MoveOutcome::GateLocked);
        assert_eq!(gate.invalid_attempts, 1);
        assert_eq!(gate.moves_used, 0);
        assert_eq!(gate.player, Point { x: 1, y: 1 });
    }

    #[test]
    fn observation_reveals_only_discovered_cells_and_no_seed() {
        let layout = generate_layout([9u8; 32], Difficulty::Easy, Some(0));
        let state = ChallengeState::new(layout.clone(), "/protected/*".into());
        let observation = state.observation();
        assert_eq!(observation.position, layout.entry);
        assert!(!observation.known.is_empty());
        assert!(observation.known.len() < layout.cells.len());
        assert!(!observation.exit_visible);
        let known_exit = observation.known.iter().any(|cell| cell.kind == "exit");
        assert_eq!(known_exit, observation.exit_visible);
        let json = serde_json::to_string(&observation).unwrap();
        assert!(!json.contains("\"seed\""));
        assert!(!json.contains("\"cells\""));
        assert!(!json.contains(&layout.cells));
        assert!(state.state_size().unwrap() <= MAX_STATE_BYTES);
        state.validate().unwrap();
    }

    #[test]
    fn clearance_signs_verifies_and_rejects_tamper_expiry_scope_host_binding() {
        let seed = derive_clearance_seed(&[7u8; 32]);
        let public = clearance_public_key_b64(&seed);
        let verifying = parse_clearance_public_key(&public).unwrap();
        let mut keys = HashMap::new();
        keys.insert(CLEARANCE_KEY_ID.to_string(), verifying);
        let binding = "binding-secret-token";
        let now = 1_700_000_000i64;
        let claims = ClearanceClaims {
            v: 1,
            kid: CLEARANCE_KEY_ID.into(),
            host: "app.example.test".into(),
            scope: "/protected/*".into(),
            binding_hash: hash_binding_token(binding),
            challenge_id_hash: sha256_hex(b"challenge-id"),
            iat: now,
            exp: now + CLEARANCE_TTL_SECS as i64,
            nonce: "nonce-123".into(),
        };
        let token = sign_clearance(&seed, &claims).unwrap();
        let parsed = verify_clearance(
            &token,
            &keys,
            "app.example.test",
            "/protected/page",
            Some(binding),
            now + 1,
        )
        .unwrap();
        assert_eq!(parsed, claims);

        assert_eq!(
            verify_clearance(
                &token,
                &keys,
                "other.test",
                "/protected/page",
                Some(binding),
                now
            ),
            Err(ClearanceError::WrongHost)
        );
        assert_eq!(
            verify_clearance(
                &token,
                &keys,
                "app.example.test",
                "/other",
                Some(binding),
                now
            ),
            Err(ClearanceError::ScopeMismatch)
        );
        assert_eq!(
            verify_clearance(
                &token,
                &keys,
                "app.example.test",
                "/protected/page",
                Some("other"),
                now
            ),
            Err(ClearanceError::BindingMismatch)
        );
        assert_eq!(
            verify_clearance(
                &token,
                &keys,
                "app.example.test",
                "/protected/page",
                Some(binding),
                now + 91
            ),
            Err(ClearanceError::Expired)
        );
        let mut tampered = token.clone().into_bytes();
        let last = tampered.len() - 2;
        tampered[last] = if tampered[last] == b'A' { b'B' } else { b'A' };
        assert_eq!(
            verify_clearance(
                &String::from_utf8(tampered).unwrap(),
                &keys,
                "app.example.test",
                "/protected/page",
                Some(binding),
                now + 1
            ),
            Err(ClearanceError::InvalidSignature)
        );
        let unknown = sign_clearance(&[8u8; 32], &claims).unwrap();
        assert_eq!(
            verify_clearance_signature(&unknown, &keys),
            Err(ClearanceError::InvalidSignature)
        );
        let mut unknown_key = claims.clone();
        unknown_key.kid = "clearance-v0".into();
        assert_eq!(
            sign_clearance(&seed, &unknown_key),
            Err(ClearanceError::InvalidClaims)
        );
    }
}
