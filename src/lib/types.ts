export type JsonRecord = Record<string, unknown>;

export interface AdminUser {
  id: string;
  username: string;
  role: string;
}

export interface AuthSession {
  user: AdminUser;
  auth: string;
  expires_at: string | null;
}

export interface LoginResponse {
  user: AdminUser;
  csrf_token: string;
  expires_at: string;
}

export interface LoginRequest {
  username: string;
  password: string;
  totp_code?: string;
  recovery_code?: string;
}

export interface ListResponse<T> {
  items: T[];
  next_cursor: string | null;
}

export interface DomainVerification {
  type: string;
  name: string;
  value?: string;
  expires_at: string | null;
}

export interface Domain {
  id: string;
  hostname: string;
  status: string;
  verification_state: string;
  upstream: string;
  created_at: string;
  updated_at: string;
  verification: DomainVerification | null;
}

export interface Policy {
  id: string;
  domain_id: string;
  version: number;
  state: string;
  document: JsonRecord;
  created_by: string | null;
  created_at: string;
  updated_at: string;
  published_at: string | null;
}

export interface PolicyActionResponse extends Policy {
  snapshot_version: number;
  snapshot_expires_at: string | null;
}

export interface EventItem {
  id: string;
  domain_id: string | null;
  occurred_at: string;
  rule_ids: unknown;
  action: string | null;
  risk: number | null;
  metadata: unknown;
  incident_id: string | null;
  hostname: string | null;
  method: string | null;
  route_label: string | null;
  status_class: number | null;
  duration_ms: number | null;
  outcome: string | null;
  snapshot_version: number | null;
  risk_state: string | null;
}

export interface IncidentItem {
  id: string;
  domain_id: string | null;
  opened_at: string;
  status: string;
  summary: string | null;
  confidence: number | null;
}

export interface Metrics {
  domains: {
    total: number;
    active: number;
    verified: number;
    pending: number;
  };
  policies: {
    total: number;
    draft: number;
    published: number;
    superseded: number;
  };
  audit_logs: number;
  events: number;
  incidents: number;
  domains_count: number;
  policies_count: number;
  audit_count: number;
  snapshot_version: number;
  last_snapshot_at: string | null;
  snapshot_writer_ok: boolean;
}

export interface DailyTraffic {
  date: string;
  events: number;
  avg_risk: number | null;
  max_risk: number | null;
}

export interface ActionCount {
  action: string;
  count: number;
}

export interface TrafficResponse {
  window_days: number;
  since: string;
  total_events: number;
  total_incidents: number;
  window_events: number;
  daily: DailyTraffic[];
  actions: ActionCount[];
  recent: EventItem[];
}

export interface RateLimitsResponse {
  login: {
    max_failures: number;
    window_secs: number;
    scope: string;
    storage: string;
  };
  traffic: {
    enforcement: boolean;
    note: string;
  };
}

export interface DecoySession {
  id: string;
  domain_id: string | null;
  started_at: string;
  expires_at: string;
  budget_state: unknown;
}

export interface DecoyResponse {
  items: DecoySession[];
  active: number;
  expired: number;
  total: number;
}

export interface StorageResponse {
  database: {
    size_bytes: number;
    db_bytes: number;
    wal_bytes: number;
    shm_bytes: number;
  };
  snapshot: {
    exists: boolean;
    size_bytes: number;
    last_snapshot_at: string | null;
  };
  counts: {
    domains: number;
    policies: number;
    events: number;
    incidents: number;
    audit_logs: number;
    challenge_sessions: number;
    decoy_sessions: number;
  };
  retention: {
    events_days: number;
    incidents_days: number;
    audit_days: number;
    challenge_ttl_secs: number;
    decoy_ttl_secs: number;
  };
}

export interface SecretMetadata {
  id: string;
  user_id: string;
  username: string | null;
  type: string;
  key_id: string;
  format_version: number;
  created_at: string;
}

export interface ApiTokenMetadata {
  id: string;
  user_id: string;
  username: string | null;
  name: string;
  created_at: string;
  expires_at: string | null;
  last_used_at: string | null;
  revoked_at: string | null;
}

export interface SecurityResponse {
  master_key_id: string;
  secure_cookies: boolean;
  session_ttl_secs: number;
  active_sessions: number;
  recovery_codes_unused: number;
  secrets: SecretMetadata[];
  api_tokens: ApiTokenMetadata[];
}

export interface ChallengeExemptions {
  extensions: string[];
  paths: string[];
}

export interface SettingsResponse {
  bind: string;
  master_key_id: string;
  snapshot_ttl_secs: number;
  snapshot_refresh_secs: number;
  session_ttl_secs: number;
  login_max_failures: number;
  login_window_secs: number;
  argon2_memory_kib: number;
  argon2_iterations: number;
  argon2_parallelism: number;
  secure_cookies: boolean;
  static_frontend_enabled: boolean;
  challenge_exemptions: ChallengeExemptions;
  snapshot_version: number;
  last_snapshot_at: string | null;
}

export interface AuditItem {
  id: string;
  actor_id: string | null;
  actor_username: string | null;
  action: string;
  target: string | null;
  time: string;
  outcome: string;
  policy_version: number | null;
  details: unknown;
}

export interface HealthLive {
  status: string;
}

export interface HealthReady {
  status: string;
  checks: {
    db: boolean;
    master_key: boolean;
    snapshot_writer: boolean;
  };
  last_snapshot_at: string | null;
  snapshot_error: string | null;
}

export interface ChallengeOutcomeDay {
  date: string;
  issued: number;
  completed: number;
  expired_abandoned: number;
  superseded: number;
  invalid_attempts: number;
  fallback_sessions: number;
}

export interface ChallengeOutcomes {
  window_days: number;
  window_start: string;
  window_end: string;
  metrics_since: string | null;
  coverage: "complete" | "partial" | "unknown";
  issued: number;
  completed: number;
  expired_abandoned: number;
  superseded: number;
  invalid_attempts: number;
  fallback_sessions: number;
  completion_rate: number | null;
  daily: ChallengeOutcomeDay[];
  note: string;
}

export interface ChallengeMetrics {
  active_sessions: number;
  expired_pending_purge: number;
  completed_24h: number;
  total_sessions: number;
  server_authority: boolean;
  challenge_ttl_secs: number;
  clearance_ttl_secs: number;
  max_moves: number;
  max_invalid_attempts: number;
  issue_limit_per_session: number;
  issue_limit_per_ip: number;
  issue_window_secs: number;
  cleanup_interval_secs: number;
  clearance_key_id: string;
  clearance_ttl_default_secs: number;
  challenge_exemptions: ChallengeExemptions;
  outcomes: ChallengeOutcomes;
}
