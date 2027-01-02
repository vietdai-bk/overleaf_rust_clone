export type CompilerEngine = 'pdflatex' | 'xelatex' | 'lualatex' | 'tectonic';
export type ProjectRole = 'owner' | 'editor' | 'viewer';

export interface User {
  id: string;
  email: string;
  display_name: string;
  color: string;
  is_admin?: boolean;
  disabled?: boolean;
  is_guest?: boolean;
  created_at?: string;
}

export interface UserSearchHit {
  id: string;
  email: string;
  display_name: string;
  color: string;
}

export interface AdminUserSummary {
  id: string;
  email: string;
  display_name: string;
  color: string;
  is_admin: boolean;
  disabled: boolean;
  project_count: number;
  created_at: string;
}

export interface AdminUsersResponse {
  users: AdminUserSummary[];
  stats: {
    total_users: number;
    active_ws_rooms: number;
    max_concurrent_compiles: number;
    available_compile_slots: number;
  };
}

export interface Project {
  id: string;
  name: string;
  main_file: string;
  compiler: CompilerEngine;
  source_dir?: string | null;
  role?: ProjectRole;
  created_at: string;
  updated_at: string;
}

export interface ProjectMember {
  project_id: string;
  user_id: string;
  email: string;
  display_name: string;
  color: string;
  role: ProjectRole;
  added_at: string;
}

export interface ShareLink {
  id: string;
  project_id: string;
  token: string;
  role: ProjectRole;
  enabled: boolean;
  created_at: string;
}

export interface ShareLinkInfo {
  project_name: string;
  role: ProjectRole;
  allow_guest_share: boolean;
}

export interface ProjectPresenceUser {
  user_id: string;
  display_name: string;
  color: string;
  role: ProjectRole;
  active_file: string | null;
}

export interface SnapshotSummary {
  id: string;
  project_id: string;
  label: string | null;
  author_id: string;
  author_name: string;
  is_auto: boolean;
  file_count: number;
  created_at: string;
}

export type DiffLineKind = 'context' | 'add' | 'del';

export interface DiffLine {
  kind: DiffLineKind;
  old_line: number | null;
  new_line: number | null;
  text: string;
}

export interface DiffHunk {
  old_start: number;
  new_start: number;
  lines: DiffLine[];
}

export interface FileDiff {
  path: string;
  status: 'added' | 'removed' | 'modified' | 'unchanged';
  is_binary: boolean;
  additions: number;
  deletions: number;
  hunks: DiffHunk[];
}

export interface SnapshotDiffResponse {
  from_label: string;
  to_label: string;
  files: FileDiff[];
}

export interface CommentMessage {
  id: string;
  thread_id: string;
  author_id: string;
  author_name: string;
  author_color: string;
  body: string;
  created_at: string;
}

export interface CommentThread {
  id: string;
  project_id: string;
  file_path: string;
  line_start: number;
  line_end: number;
  quote: string | null;
  resolved: boolean;
  author_id: string;
  author_name: string;
  author_color: string;
  created_at: string;
  updated_at: string;
  messages: CommentMessage[];
}

export interface FileEntry {
  path: string;
  name: string;
  is_dir: boolean;
  size: number;
  is_binary: boolean;
  modified_at: string | null;
}

export type DiagnosticSeverity = 'error' | 'warning' | 'info';

export interface Diagnostic {
  severity: DiagnosticSeverity;
  file: string;
  line: number | null;
  message: string;
  context: string | null;
}

export interface CompileResult {
  success: boolean;
  exit_code: number | null;
  duration_ms: number;
  pdf_ready: boolean;
  diagnostics: Diagnostic[];
  raw_log: string;
  compiled_at: string;
}

export interface SyncTexForwardTarget {
  page: number;
  x: number;
  y: number;
  h: number;
  v: number;
  width: number;
  height: number;
}

export interface SyncTexInverseResult {
  file: string;
  line: number;
  column: number;
}

export interface TemplateInfo {
  id: string;
  name: string;
  description: string;
  default_compiler: CompilerEngine;
  main_file: string;
}

export interface ToolchainStatus {
  pdflatex: boolean;
  xelatex: boolean;
  lualatex: boolean;
  latexmk: boolean;
  synctex: boolean;
  docker: boolean;
  tectonic: boolean;
}

export interface HealthInfo {
  status: string;
  version: string;
  auth_required: boolean;
  allow_register?: boolean;
  allow_guest_share?: boolean;
  local_fs_enabled?: boolean;
  default_data_dir?: string;
  compiler_backend: string;
  toolchain: ToolchainStatus;
}

export type ProjectEvent =
  | { type: 'compile_started'; project_id: string }
  | { type: 'compile_finished'; project_id: string; result: CompileResult }
  | { type: 'files_updated'; project_id: string }
  | { type: 'comments_updated'; project_id: string }
  | { type: 'snapshots_updated'; project_id: string }
  | { type: 'members_updated'; project_id: string }
  | { type: 'presence_updated'; project_id: string; users: ProjectPresenceUser[] };
