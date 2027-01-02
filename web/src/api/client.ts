import type {
  AdminUsersResponse,
  CommentThread,
  CompileResult,
  CompilerEngine,
  FileEntry,
  HealthInfo,
  Project,
  ProjectMember,
  ProjectRole,
  ShareLink,
  ShareLinkInfo,
  SnapshotDiffResponse,
  SnapshotSummary,
  SyncTexForwardTarget,
  SyncTexInverseResult,
  TemplateInfo,
  User,
  UserSearchHit,
} from './types';

const TOKEN_KEY = 'ferrotex-token';
const SHARE_KEY = 'ferrotex-share-token';

export interface UploadFileItem {
  file: File;
  relativePath?: string;
}

export function getAuthToken(): string | null {
  return localStorage.getItem(TOKEN_KEY);
}

export function setAuthToken(token: string | null) {
  if (token) localStorage.setItem(TOKEN_KEY, token);
  else localStorage.removeItem(TOKEN_KEY);
}

export function getShareToken(): string | null {
  return localStorage.getItem(SHARE_KEY);
}

export function setShareToken(token: string | null) {
  if (token) localStorage.setItem(SHARE_KEY, token);
  else localStorage.removeItem(SHARE_KEY);
}

function buildHeaders(extra?: HeadersInit): HeadersInit {
  const headers: Record<string, string> = {};
  if (extra) {
    if (extra instanceof Headers) {
      extra.forEach((v, k) => {
        headers[k] = v;
      });
    } else if (Array.isArray(extra)) {
      for (const [k, v] of extra) headers[k] = v;
    } else {
      Object.assign(headers, extra);
    }
  }
  const token = getAuthToken();
  if (token) headers['Authorization'] = `Bearer ${token}`;
  const share = getShareToken();
  if (share) headers['X-Share-Token'] = share;
  return headers;
}

function appendAuthQuery(params: URLSearchParams): URLSearchParams {
  const token = getAuthToken();
  if (token) params.set('token', token);
  const share = getShareToken();
  if (share) params.set('share', share);
  return params;
}

async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const res = await fetch(url, {
    ...init,
    headers: buildHeaders(init?.headers),
  });
  if (!res.ok) {
    let message = `Request failed (${res.status})`;
    try {
      const body = await res.json();
      if (body?.error) message = body.error;
    } catch {
      // ignore parse errors
    }
    throw new Error(message);
  }
  if (res.status === 204) {
    return undefined as T;
  }
  return res.json() as Promise<T>;
}

export const api = {
  health(): Promise<HealthInfo> {
    return request('/api/health');
  },

  // Auth
  me(): Promise<{
    auth_required: boolean;
    allow_register?: boolean;
    allow_guest_share?: boolean;
    user: User;
  }> {
    return request('/api/auth/me');
  },

  changePassword(payload: {
    current_password: string;
    new_password: string;
  }): Promise<{ token: string; user: User }> {
    return request('/api/auth/change-password', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  // Admin user provisioning
  adminListUsers(): Promise<AdminUsersResponse> {
    return request('/api/admin/users');
  },

  adminCreateUser(payload: {
    email: string;
    display_name: string;
    password: string;
    is_admin?: boolean;
  }): Promise<User> {
    return request('/api/admin/users', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  adminUpdateUser(
    userId: string,
    payload: {
      display_name?: string;
      is_admin?: boolean;
      disabled?: boolean;
      password?: string;
      revoke_sessions?: boolean;
    },
  ): Promise<User> {
    return request(`/api/admin/users/${encodeURIComponent(userId)}`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  adminDeleteUser(userId: string): Promise<void> {
    return request(`/api/admin/users/${encodeURIComponent(userId)}`, {
      method: 'DELETE',
    });
  },

  register(payload: {
    email: string;
    display_name: string;
    password: string;
  }): Promise<{ token: string; user: User }> {
    return request('/api/auth/register', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  login(payload: { email: string; password: string }): Promise<{ token: string; user: User }> {
    return request('/api/auth/login', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  getShareLinkInfo(token: string): Promise<ShareLinkInfo> {
    return request(`/api/share/${encodeURIComponent(token)}/info`);
  },

  joinByShareLink(
    token: string,
    display_name?: string,
  ): Promise<{
    token?: string;
    user?: User;
    project: Project;
    role: ProjectRole;
    share_token: string;
  }> {
    return request(`/api/share/${encodeURIComponent(token)}/join`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ display_name }),
    });
  },

  // Templates & Projects
  listTemplates(): Promise<TemplateInfo[]> {
    return request('/api/templates');
  },

  listProjects(): Promise<Project[]> {
    return request('/api/projects');
  },

  getProject(id: string): Promise<Project> {
    return request(`/api/projects/${id}`);
  },

  pickLocalFolder(initial_dir?: string): Promise<{ path: string | null }> {
    return request('/api/local/pick-folder', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(initial_dir ? { initial_dir } : {}),
    });
  },

  createProject(payload: {
    name: string;
    template: string;
    compiler?: CompilerEngine;
    source_dir?: string;
  }): Promise<Project> {
    return request('/api/projects', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  updateProject(
    id: string,
    payload: Partial<Pick<Project, 'name' | 'main_file' | 'compiler'>> & {
      source_dir?: string;
      copy_files?: boolean;
    },
  ): Promise<Project> {
    return request(`/api/projects/${id}`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  deleteProject(id: string): Promise<void> {
    return request(`/api/projects/${id}`, { method: 'DELETE' });
  },

  // Members & Share Links
  listMembers(id: string): Promise<ProjectMember[]> {
    return request(`/api/projects/${id}/members`);
  },

  searchUsers(query: string, projectId?: string): Promise<UserSearchHit[]> {
    const q = new URLSearchParams();
    if (query.trim()) q.set('q', query.trim());
    if (projectId) q.set('project_id', projectId);
    const qs = q.toString();
    return request(`/api/users/search${qs ? `?${qs}` : ''}`);
  },

  addMember(
    id: string,
    target: { user_id?: string; query?: string; email?: string },
    role: ProjectRole,
  ): Promise<ProjectMember[]> {
    return request(`/api/projects/${id}/members`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ ...target, role }),
    });
  },

  updateMemberRole(
    id: string,
    userId: string,
    role: ProjectRole,
  ): Promise<ProjectMember[]> {
    return request(`/api/projects/${id}/members/${userId}`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ role }),
    });
  },

  removeMember(id: string, userId: string): Promise<void> {
    return request(`/api/projects/${id}/members/${userId}`, { method: 'DELETE' });
  },

  listShareLinks(id: string): Promise<ShareLink[]> {
    return request(`/api/projects/${id}/share-links`);
  },

  createShareLink(id: string, role: ProjectRole): Promise<ShareLink> {
    return request(`/api/projects/${id}/share-links`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ role }),
    });
  },

  revokeShareLink(id: string, linkId: string): Promise<void> {
    return request(`/api/projects/${id}/share-links/${linkId}`, { method: 'DELETE' });
  },

  // Files
  listFiles(id: string): Promise<FileEntry[]> {
    return request(`/api/projects/${id}/files`);
  },

  readFile(id: string, path: string): Promise<{ path: string; content: string; is_binary: boolean }> {
    const q = appendAuthQuery(new URLSearchParams({ path }));
    return request(`/api/projects/${id}/file?${q.toString()}`);
  },

  rawFileUrl(id: string, path: string): string {
    const q = appendAuthQuery(new URLSearchParams({ path }));
    return `/api/projects/${id}/raw?${q.toString()}`;
  },

  writeFile(id: string, path: string, content: string): Promise<{ path: string }> {
    return request(`/api/projects/${id}/file`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ path, content }),
    });
  },

  createFolder(id: string, path: string): Promise<{ path: string }> {
    return request(`/api/projects/${id}/folder`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ path }),
    });
  },

  renameEntry(
    id: string,
    from: string,
    to: string,
  ): Promise<{ path: string; main_file?: string }> {
    return request(`/api/projects/${id}/rename`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ from, to }),
    });
  },

  deleteFile(id: string, path: string): Promise<void> {
    const q = appendAuthQuery(new URLSearchParams({ path }));
    return request(`/api/projects/${id}/file?${q.toString()}`, { method: 'DELETE' });
  },

  uploadFiles(
    id: string,
    files: Array<File | UploadFileItem>,
    dir?: string,
    emptyDirs?: string[],
  ): Promise<{ uploaded: string[]; created_dirs?: string[] }> {
    const form = new FormData();
    const cleanDir = dir?.trim().replace(/^\/+|\/+$/g, '');
    if (cleanDir) form.append('dir', cleanDir);
    if (emptyDirs) {
      for (const emptyDir of emptyDirs) {
        const cleaned = emptyDir.trim().replace(/^\/+|\/+$/g, '');
        if (cleaned) form.append('empty_dir', cleaned);
      }
    }
    for (const entry of files) {
      const file = entry instanceof File ? entry : entry.file;
      const rel =
        entry instanceof File
          ? (file as File & { webkitRelativePath?: string }).webkitRelativePath || file.name
          : entry.relativePath ||
            (file as File & { webkitRelativePath?: string }).webkitRelativePath ||
            file.name;
      form.append('path', rel);
      form.append('file', file, file.name);
    }
    return request(`/api/projects/${id}/upload`, {
      method: 'POST',
      body: form,
    });
  },

  // Compile & Preview
  compile(
    id: string,
    payload: { clean?: boolean; compiler?: CompilerEngine; main_file?: string } = {},
  ): Promise<CompileResult> {
    return request(`/api/projects/${id}/compile`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  getLog(id: string): Promise<CompileResult | null> {
    return request(`/api/projects/${id}/log`);
  },

  async fetchPdfBytes(id: string): Promise<ArrayBuffer | null> {
    const q = appendAuthQuery(new URLSearchParams({ t: String(Date.now()) }));
    const res = await fetch(`/api/projects/${id}/pdf?${q.toString()}`, {
      cache: 'no-store',
      headers: buildHeaders(),
    });
    if (res.status === 404) return null;
    if (!res.ok) throw new Error(`Failed to load PDF (${res.status})`);
    return res.arrayBuffer();
  },

  pdfDownloadUrl(id: string): string {
    const q = appendAuthQuery(new URLSearchParams());
    const qs = q.toString();
    return `/api/projects/${id}/pdf${qs ? `?${qs}` : ''}`;
  },

  exportZipUrl(id: string): string {
    const q = appendAuthQuery(new URLSearchParams());
    const qs = q.toString();
    return `/api/projects/${id}/export${qs ? `?${qs}` : ''}`;
  },

  synctexForward(
    id: string,
    file: string,
    line: number,
    column = 1,
  ): Promise<{ targets: SyncTexForwardTarget[] }> {
    return request(`/api/projects/${id}/synctex/forward`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ file, line, column }),
    });
  },

  synctexInverse(
    id: string,
    page: number,
    x: number,
    y: number,
  ): Promise<{ result: SyncTexInverseResult | null }> {
    return request(`/api/projects/${id}/synctex/inverse`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ page, x, y }),
    });
  },

  // Version History (Snapshots & Diff)
  listSnapshots(id: string): Promise<SnapshotSummary[]> {
    return request(`/api/projects/${id}/snapshots`);
  },

  createSnapshot(id: string, label?: string): Promise<SnapshotSummary> {
    return request(`/api/projects/${id}/snapshots`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ label }),
    });
  },

  diffSnapshot(id: string, snapId: string, against?: string): Promise<SnapshotDiffResponse> {
    const q = against ? `?against=${encodeURIComponent(against)}` : '';
    return request(`/api/projects/${id}/snapshots/${snapId}/diff${q}`);
  },

  restoreSnapshot(id: string, snapId: string, path?: string): Promise<{ restored: number }> {
    return request(`/api/projects/${id}/snapshots/${snapId}/restore`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(path ? { path } : {}),
    });
  },

  // Inline Comments
  listComments(id: string, includeResolved = true): Promise<CommentThread[]> {
    return request(`/api/projects/${id}/comments?include_resolved=${includeResolved}`);
  },

  createComment(
    id: string,
    payload: {
      file_path: string;
      line_start: number;
      line_end?: number;
      quote?: string;
      body: string;
    },
  ): Promise<CommentThread> {
    return request(`/api/projects/${id}/comments`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(payload),
    });
  },

  replyComment(id: string, threadId: string, body: string): Promise<CommentThread> {
    return request(`/api/projects/${id}/comments/${threadId}/reply`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ body }),
    });
  },

  setCommentResolved(id: string, threadId: string, resolved: boolean): Promise<CommentThread> {
    return request(`/api/projects/${id}/comments/${threadId}`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ resolved }),
    });
  },

  deleteComment(id: string, threadId: string): Promise<void> {
    return request(`/api/projects/${id}/comments/${threadId}`, { method: 'DELETE' });
  },

  // WebSockets
  wsUrl(id: string): string {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const q = appendAuthQuery(new URLSearchParams());
    const qs = q.toString();
    return `${proto}//${window.location.host}/ws/projects/${id}${qs ? `?${qs}` : ''}`;
  },

  docWsUrl(id: string, path: string): string {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const q = appendAuthQuery(new URLSearchParams({ path }));
    return `${proto}//${window.location.host}/ws/doc/${id}?${q.toString()}`;
  },
};
