import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  Archive,
  BookMarked,
  CheckCircle2,
  ChevronDown,
  Eye,
  FolderOpen,
  History,
  Loader2,
  MessageSquare,
  Moon,
  Play,
  Settings,
  Share2,
  ShieldCheck,
  Sun,
  UserRound,
} from 'lucide-react';
import { api, setAuthToken, setShareToken } from './api/client';
import type {
  CommentThread,
  CompileResult,
  CompilerEngine,
  Diagnostic,
  FileEntry,
  HealthInfo,
  Project,
  ProjectEvent,
  ProjectPresenceUser,
  ShareLinkInfo,
  SyncTexForwardTarget,
  TemplateInfo,
  User,
} from './api/types';
import { extractLabelsAndCitations, extractOutline } from './editor/latexLanguage';
import { LatexEditor, type LatexEditorHandle } from './editor/LatexEditor';
import type { PeerPresence } from './editor/yjsProvider';
import { AdminPanel } from './components/AdminPanel';
import { AuthModal } from './components/AuthModal';
import { BibManagerPanel } from './components/BibManagerPanel';
import { CommentsPanel, type PendingCommentDraft } from './components/CommentsPanel';
import { FileTree } from './components/FileTree';
import { HistoryModal } from './components/HistoryModal';
import { LogsDrawer } from './components/LogsDrawer';
import { OutlinePanel } from './components/OutlinePanel';
import { PdfViewer } from './components/PdfViewer';
import { ProjectModal } from './components/ProjectModal';
import { ProjectSettingsModal } from './components/ProjectSettingsModal';
import { ShareModal } from './components/ShareModal';

interface Toast {
  id: number;
  text: string;
  isError?: boolean;
}

const STORAGE_THEME = 'ferrotex-theme';
const STORAGE_SIDEBAR_W = 'ferrotex-sidebar-w';
const STORAGE_PDF_W = 'ferrotex-pdf-w';
const STORAGE_AUTO_COMPILE = 'ferrotex-auto-compile';

export function App() {
  const [theme, setTheme] = useState<'light' | 'dark'>(() => {
    const saved = localStorage.getItem(STORAGE_THEME);
    return saved === 'dark' ? 'dark' : 'light';
  });
  const [sidebarWidth, setSidebarWidth] = useState(() =>
    Number(localStorage.getItem(STORAGE_SIDEBAR_W) || 235),
  );
  const [pdfWidth, setPdfWidth] = useState(() =>
    Number(localStorage.getItem(STORAGE_PDF_W) || Math.max(380, Math.round(window.innerWidth * 0.4))),
  );
  const [logsOpen, setLogsOpen] = useState(false);
  const [logsHeight, setLogsHeight] = useState(190);
  const [autoCompile, setAutoCompile] = useState(
    () => localStorage.getItem(STORAGE_AUTO_COMPILE) !== 'false',
  );

  const [currentUser, setCurrentUser] = useState<User | null>(null);
  const [authRequired, setAuthRequired] = useState(false);
  const [allowRegister, setAllowRegister] = useState(true);
  const [allowGuestShare, setAllowGuestShare] = useState(true);
  const [pendingShareToken, setPendingShareToken] = useState<string | null>(null);
  const [pendingShareInfo, setPendingShareInfo] = useState<ShareLinkInfo | null>(null);
  const [adminOpen, setAdminOpen] = useState(false);

  const [templates, setTemplates] = useState<TemplateInfo[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const [activeProject, setActiveProject] = useState<Project | null>(null);
  const [files, setFiles] = useState<FileEntry[]>([]);
  const [activePath, setActivePath] = useState<string | null>(null);
  const [activeIsBinary, setActiveIsBinary] = useState(false);
  const [fileCache, setFileCache] = useState<Record<string, string>>({});
  const [peers, setPeers] = useState<PeerPresence[]>([]);
  const [projectPeers, setProjectPeers] = useState<ProjectPresenceUser[]>([]);

  const [comments, setComments] = useState<CommentThread[]>([]);
  const [commentsOpen, setCommentsOpen] = useState(false);
  const [bibOpen, setBibOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [health, setHealth] = useState<HealthInfo | null>(null);
  const [commentDraft, setCommentDraft] = useState<PendingCommentDraft | null>(null);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [historyRefreshSeq, setHistoryRefreshSeq] = useState(0);
  const [shareOpen, setShareOpen] = useState(false);
  const [authOpen, setAuthOpen] = useState(false);

  const [compileResult, setCompileResult] = useState<CompileResult | null>(null);
  const [compiling, setCompiling] = useState(false);
  const [pdfBytes, setPdfBytes] = useState<ArrayBuffer | null>(null);
  const [highlightTarget, setHighlightTarget] = useState<{
    target: SyncTexForwardTarget;
    seq: number;
  } | null>(null);
  const [modalOpen, setModalOpen] = useState(false);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [draggingPane, setDraggingPane] = useState<'sidebar' | 'pdf' | 'logs' | null>(null);

  const editorRef = useRef<LatexEditorHandle | null>(null);
  const fileCacheRef = useRef(fileCache);
  fileCacheRef.current = fileCache;
  const activePathRef = useRef<string | null>(activePath);
  activePathRef.current = activePath;
  const currentUserRef = useRef<User | null>(currentUser);
  currentUserRef.current = currentUser;
  const projectWsRef = useRef<WebSocket | null>(null);
  const autoCompileTimerRef = useRef<number | null>(null);
  const highlightSeqRef = useRef(0);
  const jumpSeqRef = useRef(0);
  const [pendingJump, setPendingJump] = useState<{
    file: string;
    line: number;
    col?: number;
    seq: number;
  } | null>(null);
  const lastPdfCompiledAtRef = useRef<string | null>(null);

  const activeRole = activeProject?.role ?? 'owner';
  const canEdit = activeRole === 'owner' || activeRole === 'editor';
  const canManage = activeRole === 'owner';

  const toast = useCallback((text: string, isError = false) => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev, { id, text, isError }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 3200);
  }, []);

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', theme);
    localStorage.setItem(STORAGE_THEME, theme);
  }, [theme]);

  useEffect(() => {
    localStorage.setItem(STORAGE_AUTO_COMPILE, String(autoCompile));
  }, [autoCompile]);

  const loadPdf = useCallback(async (projectId: string) => {
    try {
      const bytes = await api.fetchPdfBytes(projectId);
      setPdfBytes(bytes);
    } catch {
      setPdfBytes(null);
    }
  }, []);

  const loadComments = useCallback(async (projectId: string) => {
    try {
      const list = await api.listComments(projectId, true);
      setComments(list);
    } catch {
      setComments([]);
    }
  }, []);

  const resetWorkspaceState = useCallback(() => {
    if (autoCompileTimerRef.current) {
      window.clearTimeout(autoCompileTimerRef.current);
      autoCompileTimerRef.current = null;
    }
    if (projectWsRef.current) {
      projectWsRef.current.close();
      projectWsRef.current = null;
    }
    lastPdfCompiledAtRef.current = null;
    setProjects([]);
    setActiveProject(null);
    setFiles([]);
    setActivePath(null);
    setActiveIsBinary(false);
    setFileCache({});
    setPeers([]);
    setProjectPeers([]);
    setComments([]);
    setCommentDraft(null);
    setCompileResult(null);
    setCompiling(false);
    setPdfBytes(null);
    setHighlightTarget(null);
    setPendingJump(null);
    setCommentsOpen(false);
    setBibOpen(false);
    setLogsOpen(false);
    setHistoryOpen(false);
    setSettingsOpen(false);
    setShareOpen(false);
    setModalOpen(false);
    setAdminOpen(false);
  }, []);

  const openFile = useCallback(
    async (projectId: string, path: string, knownBinary = false) => {
      setActivePath(path);
      if (knownBinary) {
        setActiveIsBinary(true);
        return;
      }
      if (fileCacheRef.current[path] !== undefined) {
        setActiveIsBinary(false);
        return;
      }
      try {
        const res = await api.readFile(projectId, path);
        setActiveIsBinary(res.is_binary);
        if (!res.is_binary) {
          setFileCache((prev) => ({ ...prev, [path]: res.content }));
        }
      } catch (err) {
        toast(err instanceof Error ? err.message : 'Failed to open file', true);
      }
    },
    [toast],
  );

  const loadProject = useCallback(
    async (project: Project) => {
      if (autoCompileTimerRef.current) {
        window.clearTimeout(autoCompileTimerRef.current);
        autoCompileTimerRef.current = null;
      }
      lastPdfCompiledAtRef.current = null;
      setPdfBytes(null);
      setPendingJump(null);
      setActiveProject(project);
      setFileCache({});
      setHighlightTarget(null);
      setActivePath(null);
      setActiveIsBinary(false);
      setPeers([]);
      setProjectPeers([]);
      setCommentDraft(null);

      try {
        const [entryList, logRes] = await Promise.all([
          api.listFiles(project.id),
          api.getLog(project.id),
          loadComments(project.id),
        ]);
        setFiles(entryList);
        setCompileResult(logRes);

        const defaultFile =
          entryList.find((e) => !e.is_dir && e.path === project.main_file) ??
          entryList.find((e) => !e.is_dir && e.name.endsWith('.tex')) ??
          entryList.find((e) => !e.is_dir);

        if (defaultFile) {
          await openFile(project.id, defaultFile.path, defaultFile.is_binary);
        }

        // Preload text .tex/.bib files for project-wide \ref and \cite completion.
        const indexable = entryList.filter(
          (e) =>
            !e.is_dir &&
            !e.is_binary &&
            (e.name.endsWith('.tex') || e.name.endsWith('.bib')) &&
            e.size < 300_000,
        );
        void Promise.all(
          indexable.map(async (f) => {
            if (f.path === defaultFile?.path) return;
            try {
              const r = await api.readFile(project.id, f.path);
              if (!r.is_binary) {
                setFileCache((prev) =>
                  prev[f.path] !== undefined ? prev : { ...prev, [f.path]: r.content },
                );
              }
            } catch {
              // ignore preload failures
            }
          }),
        );

        await loadPdf(project.id);
      } catch (err) {
        toast(err instanceof Error ? err.message : 'Failed to load project', true);
      }
    },
    [loadComments, loadPdf, openFile, toast],
  );

  const bootstrap = useCallback(async (preferredProjectId?: string) => {
    try {
      const [meRes, tpls, list, healthRes] = await Promise.all([
        api.me().catch(() => null),
        api.listTemplates(),
        api.listProjects().catch(() => [] as Project[]),
        api.health().catch(() => null),
      ]);
      setTemplates(tpls);
      if (healthRes) {
        setHealth(healthRes);
        setAuthRequired(Boolean(healthRes.auth_required));
        if (healthRes.allow_register !== undefined) setAllowRegister(healthRes.allow_register);
        if (healthRes.allow_guest_share !== undefined) {
          setAllowGuestShare(healthRes.allow_guest_share);
        }
      }
      if (meRes) {
        setAuthRequired(meRes.auth_required);
        if (meRes.allow_register !== undefined) setAllowRegister(meRes.allow_register);
        if (meRes.allow_guest_share !== undefined) {
          setAllowGuestShare(meRes.allow_guest_share);
        }
        setCurrentUser(meRes.user);
        if (window.location.pathname === '/admin' && meRes.user.is_admin) {
          setAdminOpen(true);
        }
      } else {
        setCurrentUser(null);
        setAdminOpen(false);
        setAuthOpen(true);
      }
      setProjects(list);
      if (list.length > 0) {
        const chosen =
          (preferredProjectId && list.find((p) => p.id === preferredProjectId)) || list[0];
        await loadProject(chosen);
      } else {
        resetWorkspaceState();
      }
    } catch (err) {
      toast(err instanceof Error ? err.message : 'Backend unavailable', true);
    }
  }, [loadProject, resetWorkspaceState, toast]);

  // Initial bootstrap (also handles ?share=<token> URLs).
  useEffect(() => {
    const params = new URLSearchParams(window.location.search);
    const shareParam = params.get('share');
    if (shareParam) {
      window.history.replaceState({}, '', window.location.pathname);
      setShareToken(shareParam);
      Promise.all([
        api.health().catch(() => null),
        api.getShareLinkInfo(shareParam).catch(() => null),
        api.me().catch(() => null),
      ])
        .then(async ([healthRes, shareInfo, meRes]) => {
          if (healthRes) {
            setHealth(healthRes);
            setAuthRequired(Boolean(healthRes.auth_required));
            if (healthRes.allow_register !== undefined) setAllowRegister(healthRes.allow_register);
            if (healthRes.allow_guest_share !== undefined) {
              setAllowGuestShare(healthRes.allow_guest_share);
            }
          }
          setPendingShareInfo(shareInfo);
          if (!shareInfo) {
            setShareToken(null);
            toast('Share link is invalid or has been revoked', true);
            await bootstrap();
            return;
          }
          if (meRes) {
            setAuthRequired(meRes.auth_required);
            if (meRes.allow_register !== undefined) setAllowRegister(meRes.allow_register);
            if (meRes.allow_guest_share !== undefined) {
              setAllowGuestShare(meRes.allow_guest_share);
            }
            if (meRes.user.id !== 'local-user' && !meRes.user.is_guest) {
              const joined = await api.joinByShareLink(shareParam);
              setShareToken(null);
              setPendingShareInfo(null);
              setCurrentUser(meRes.user);
              await bootstrap(joined.project.id);
              toast(
                `Joined "${joined.project.name}" (${joined.role === 'editor' ? 'Can edit' : 'View only'})`,
              );
              return;
            }
          }
          setPendingShareToken(shareParam);
          setAuthOpen(true);
        })
        .catch(() => {
          setPendingShareToken(shareParam);
          setAuthOpen(true);
        });
      return;
    }
    void bootstrap();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Project-level WebSocket event stream (compile status, file changes, comments, snapshots, presence, role updates).
  useEffect(() => {
    if (!activeProject) return;
    const projectId = activeProject.id;
    const prevRole = activeProject.role;
    let closed = false;
    const ws = new WebSocket(api.wsUrl(projectId));
    projectWsRef.current = ws;

    ws.onopen = () => {
      if (closed) return;
      ws.send(JSON.stringify({ type: 'active_file', path: activePathRef.current }));
    };

    ws.onmessage = (evt) => {
      if (closed) return;
      try {
        const event = JSON.parse(evt.data) as ProjectEvent;
        if (event.type === 'compile_started') {
          setCompiling(true);
        } else if (event.type === 'compile_finished') {
          setCompiling(false);
          setCompileResult(event.result);
          if (
            event.result.pdf_ready &&
            lastPdfCompiledAtRef.current !== event.result.compiled_at
          ) {
            lastPdfCompiledAtRef.current = event.result.compiled_at;
            void loadPdf(projectId);
          }
        } else if (event.type === 'files_updated') {
          void api.listFiles(projectId).then(setFiles).catch(() => {});
        } else if (event.type === 'comments_updated') {
          void loadComments(projectId);
        } else if (event.type === 'snapshots_updated') {
          setHistoryRefreshSeq((s) => s + 1);
        } else if (event.type === 'presence_updated') {
          const selfId = currentUserRef.current?.id;
          setProjectPeers(event.users.filter((u) => !selfId || u.user_id !== selfId));
        } else if (event.type === 'members_updated') {
          api
            .getProject(projectId)
            .then((updated) => {
              if (closed) return;
              setActiveProject(updated);
              setProjects((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
              if (updated.role && prevRole && updated.role !== prevRole) {
                toast(
                  `Your permission is now: ${
                    updated.role === 'editor'
                      ? 'Can edit'
                      : updated.role === 'viewer'
                        ? 'View only'
                        : 'Owner'
                  }`,
                );
              }
            })
            .catch(() => {
              if (closed) return;
              toast('Access to this project was revoked', true);
              void bootstrap();
            });
        }
      } catch {
        // ignore non-JSON frames
      }
    };

    return () => {
      closed = true;
      if (projectWsRef.current === ws) projectWsRef.current = null;
      ws.close();
    };
  }, [activeProject?.id, activeProject?.role, bootstrap, loadComments, loadPdf, toast]);

  // Notify project presence socket whenever the user switches files.
  useEffect(() => {
    const ws = projectWsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ type: 'active_file', path: activePath }));
    }
  }, [activePath]);

  const runCompile = useCallback(
    async (clean = false, overrides?: { compiler?: CompilerEngine; main_file?: string }) => {
      if (!activeProject || compiling || !canEdit) return;
      setCompiling(true);
      try {
        // Server automatically flushes all dirty CRDT rooms before invoking latexmk.
        const res = await api.compile(activeProject.id, {
          clean,
          compiler: overrides?.compiler ?? activeProject.compiler,
          main_file: overrides?.main_file ?? activeProject.main_file,
        });
        setCompileResult(res);
        if (res.pdf_ready && lastPdfCompiledAtRef.current !== res.compiled_at) {
          lastPdfCompiledAtRef.current = res.compiled_at;
          await loadPdf(activeProject.id);
        }
        const errCount = res.diagnostics.filter((d) => d.severity === 'error').length;
        if (!res.success || errCount > 0) {
          setLogsOpen(true);
        }
      } catch (err) {
        toast(err instanceof Error ? err.message : 'Compilation failed', true);
      } finally {
        setCompiling(false);
      }
    },
    [activeProject, canEdit, compiling, loadPdf, toast],
  );

  // Compile initial project automatically once loaded if no PDF exists yet.
  const initialAutoTriggeredRef = useRef<Set<string>>(new Set());
  useEffect(() => {
    if (
      activeProject &&
      canEdit &&
      activePath &&
      !pdfBytes &&
      !compileResult &&
      !compiling &&
      !initialAutoTriggeredRef.current.has(activeProject.id)
    ) {
      initialAutoTriggeredRef.current.add(activeProject.id);
      void runCompile(false);
    }
  }, [activeProject, activePath, canEdit, pdfBytes, compileResult, compiling, runCompile]);

  const handleContentSnapshot = useCallback(
    (newContent: string, isLocalEdit: boolean) => {
      if (!activePath) return;
      setFileCache((prev) =>
        prev[activePath] === newContent ? prev : { ...prev, [activePath]: newContent },
      );

      if (isLocalEdit && autoCompile && canEdit) {
        if (autoCompileTimerRef.current) {
          window.clearTimeout(autoCompileTimerRef.current);
        }
        autoCompileTimerRef.current = window.setTimeout(() => {
          void runCompile(false);
        }, 1600);
      }
    },
    [activePath, autoCompile, canEdit, runCompile],
  );

  const handleSaveAndCompile = useCallback(() => {
    if (autoCompileTimerRef.current) {
      window.clearTimeout(autoCompileTimerRef.current);
    }
    void runCompile(false);
  }, [runCompile]);

  const handleForwardSyncTex = useCallback(
    async (line: number, column: number) => {
      if (!activeProject || !activePath) return;
      try {
        const res = await api.synctexForward(activeProject.id, activePath, line, column);
        if (res.targets.length === 0) {
          toast('No SyncTeX mapping found for this line.');
          return;
        }
        highlightSeqRef.current += 1;
        setHighlightTarget({ target: res.targets[0], seq: highlightSeqRef.current });
      } catch (err) {
        toast(err instanceof Error ? err.message : 'SyncTeX forward failed', true);
      }
    },
    [activeProject, activePath, toast],
  );

  const handleInverseSyncTex = useCallback(
    async (page: number, x: number, y: number) => {
      if (!activeProject) return;
      try {
        const res = await api.synctexInverse(activeProject.id, page, x, y);
        if (!res.result) {
          toast('No source line found at this PDF location.');
          return;
        }
        const { file, line, column } = res.result;
        if (file === activePath) {
          editorRef.current?.jumpToLine(line, column > 0 ? column : 1);
        } else {
          jumpSeqRef.current += 1;
          setPendingJump({
            file,
            line,
            col: column > 0 ? column : 1,
            seq: jumpSeqRef.current,
          });
          await openFile(activeProject.id, file);
        }
      } catch (err) {
        toast(err instanceof Error ? err.message : 'SyncTeX inverse failed', true);
      }
    },
    [activeProject, activePath, openFile, toast],
  );

  const jumpToDiagnostic = useCallback(
    async (diag: Diagnostic) => {
      if (!activeProject || !diag.file) return;
      const line = diag.line ?? 1;
      if (diag.file === activePath) {
        editorRef.current?.jumpToLine(line, 1);
      } else {
        jumpSeqRef.current += 1;
        setPendingJump({
          file: diag.file,
          line,
          col: 1,
          seq: jumpSeqRef.current,
        });
        await openFile(activeProject.id, diag.file);
      }
    },
    [activeProject, activePath, openFile],
  );

  const handleEngineChange = async (engine: CompilerEngine) => {
    if (!activeProject || !canEdit) return;
    try {
      const updated = await api.updateProject(activeProject.id, { compiler: engine });
      setActiveProject(updated);
      setProjects((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
      toast(`Compiler set to ${engine}`);
      await runCompile(true, { compiler: engine });
    } catch (err) {
      toast(err instanceof Error ? err.message : 'Failed to update compiler', true);
    }
  };

  // Resizable split drag listeners
  useEffect(() => {
    if (!draggingPane) return;
    const onMove = (e: MouseEvent) => {
      if (draggingPane === 'sidebar') {
        const w = Math.min(Math.max(e.clientX, 170), 420);
        setSidebarWidth(w);
        localStorage.setItem(STORAGE_SIDEBAR_W, String(w));
      } else if (draggingPane === 'pdf') {
        const w = Math.min(Math.max(window.innerWidth - e.clientX, 260), window.innerWidth - 460);
        setPdfWidth(w);
        localStorage.setItem(STORAGE_PDF_W, String(w));
      } else if (draggingPane === 'logs') {
        const h = Math.min(Math.max(window.innerHeight - e.clientY, 100), 440);
        setLogsHeight(h);
      }
    };
    const onUp = () => setDraggingPane(null);
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
    return () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
  }, [draggingPane]);

  const activeContent = activePath ? fileCache[activePath] ?? '' : '';
  const outline = useMemo(() => extractOutline(activeContent), [activeContent]);
  const completionIndex = useMemo(() => extractLabelsAndCitations(fileCache), [fileCache]);
  const completionIndexRef = useRef(completionIndex);
  completionIndexRef.current = completionIndex;

  const openCommentCount = useMemo(
    () => comments.filter((c) => !c.resolved).length,
    [comments],
  );
  const commentedLinesForActive = useMemo(() => {
    if (!activePath) return [];
    const lines: number[] = [];
    for (const c of comments) {
      if (!c.resolved && c.file_path === activePath) {
        for (let ln = c.line_start; ln <= c.line_end; ln++) lines.push(ln);
      }
    }
    return lines;
  }, [comments, activePath]);

  const errorCount = compileResult?.diagnostics.filter((d) => d.severity === 'error').length ?? 0;
  const warnCount = compileResult?.diagnostics.filter((d) => d.severity === 'warning').length ?? 0;
  const isImageActive = activePath ? /\.(png|jpe?g|gif|webp|bmp|svg)$/i.test(activePath) : false;

  const onlineUserIds = useMemo(
    () => new Set(projectPeers.map((u) => u.user_id)),
    [projectPeers],
  );

  const onlineCollaborators = useMemo(() => {
    const cursorByName = new Map<string, number | undefined>();
    for (const p of peers) {
      if (p.cursorOffset !== undefined) cursorByName.set(p.name, p.cursorOffset);
    }
    const merged: Array<{
      key: string;
      name: string;
      color: string;
      role?: string;
      activeFile: string | null;
      cursorOffset?: number;
    }> = [];
    const seenNames = new Set<string>();
    for (const u of projectPeers) {
      seenNames.add(u.display_name);
      merged.push({
        key: u.user_id,
        name: u.display_name,
        color: u.color,
        role: u.role === 'owner' ? 'Owner' : u.role === 'editor' ? 'Can edit' : 'View only',
        activeFile: u.active_file,
        cursorOffset: u.active_file === activePath ? cursorByName.get(u.display_name) : undefined,
      });
    }
    for (const p of peers) {
      if (!seenNames.has(p.name)) {
        merged.push({
          key: `crdt-${p.clientId}`,
          name: p.name,
          color: p.color,
          activeFile: activePath,
          cursorOffset: p.cursorOffset,
        });
      }
    }
    return merged;
  }, [projectPeers, peers, activePath]);

  return (
    <div className="app-shell">
      <header className="studio-header">
        <div className="header-group">
          <div className="brand-mark">
            <span className="brand-glyph">Fx</span>
            <span>FerroTeX</span>
          </div>

          <button className="project-switcher-btn" onClick={() => setModalOpen(true)}>
            <FolderOpen size={14} style={{ color: 'var(--ink-muted)', flexShrink: 0 }} />
            <span className="project-switcher-name">
              {activeProject?.name ?? 'Select project'}
            </span>
            <ChevronDown size={13} style={{ color: 'var(--ink-muted)', flexShrink: 0 }} />
          </button>

          {activeProject && (
            <select
              className="engine-select"
              aria-label="Compiler engine"
              disabled={!canEdit}
              value={activeProject.compiler}
              onChange={(e) => void handleEngineChange(e.target.value as CompilerEngine)}
            >
              <option value="pdflatex">pdfLaTeX</option>
              <option value="xelatex">XeLaTeX</option>
              <option value="lualatex">LuaLaTeX</option>
              <option value="tectonic">Tectonic (Portable)</option>
            </select>
          )}
        </div>

        <div className="header-group">
          {activeProject && !canEdit && (
            <span className="role-pill-readonly" title="You have view-only access to this project">
              <Eye size={12} />
              <span>View only</span>
            </span>
          )}

          {onlineCollaborators.length > 0 && (
            <div className="peer-avatars">
              {onlineCollaborators.slice(0, 5).map((collab) => {
                const details = [collab.name, collab.role, collab.activeFile]
                  .filter(Boolean)
                  .join(' · ');
                return (
                  <button
                    key={collab.key}
                    type="button"
                    className="avatar-dot-btn"
                    title={`${details} (click to jump)`}
                    onClick={async () => {
                      if (!activeProject) return;
                      if (collab.activeFile && collab.activeFile !== activePath) {
                        await openFile(activeProject.id, collab.activeFile);
                      } else if (collab.cursorOffset !== undefined) {
                        editorRef.current?.jumpToOffset(collab.cursorOffset);
                      }
                    }}
                  >
                    <span className="avatar-dot" style={{ background: collab.color }}>
                      {collab.name.slice(0, 1).toUpperCase()}
                    </span>
                    <span className="member-online-dot" />
                  </button>
                );
              })}
              {onlineCollaborators.length > 5 && (
                <span
                  className="avatar-dot"
                  style={{ background: 'var(--bg-active)', color: 'var(--ink-primary)' }}
                  title={`${onlineCollaborators.length} collaborators online`}
                >
                  +{onlineCollaborators.length - 5}
                </span>
              )}
            </div>
          )}

          {compileResult && !compiling && (
            <button
              className={`compile-pill ${
                errorCount > 0 || !compileResult.success
                  ? 'error'
                  : warnCount > 0
                    ? 'warn'
                    : 'ok'
              }`}
              onClick={() => setLogsOpen((o) => !o)}
              title="Toggle diagnostics drawer"
            >
              {errorCount > 0 || !compileResult.success ? (
                <AlertCircle size={13} />
              ) : (
                <CheckCircle2 size={13} />
              )}
              <span>
                {errorCount > 0
                  ? `${errorCount} error${errorCount === 1 ? '' : 's'}`
                  : warnCount > 0
                    ? `${warnCount} warn`
                    : `${(compileResult.duration_ms / 1000).toFixed(1)}s`}
              </span>
            </button>
          )}

          {canEdit && (
            <label className="toggle-label" title="Auto-compile after typing">
              <input
                type="checkbox"
                checked={autoCompile}
                onChange={(e) => setAutoCompile(e.target.checked)}
              />
              <span>Auto</span>
            </label>
          )}

          <button
            className="btn btn-primary"
            disabled={!activeProject || compiling || !canEdit}
            onClick={() => void runCompile(false)}
            title="Compile (Ctrl+Enter)"
          >
            {compiling ? <Loader2 size={14} className="spin" /> : <Play size={13} />}
            <span>{compiling ? 'Compiling' : 'Compile'}</span>
          </button>

          <button
            className={`btn btn-ghost ${bibOpen ? 'active' : ''}`}
            disabled={!activeProject}
            onClick={() => {
              setBibOpen((o) => {
                if (!o) setCommentsOpen(false);
                return !o;
              });
            }}
            title="BibTeX References"
          >
            <BookMarked size={14} />
          </button>

          <button
            className={`btn btn-ghost ${commentsOpen ? 'active' : ''}`}
            disabled={!activeProject}
            onClick={() => {
              setCommentsOpen((o) => {
                if (!o) setBibOpen(false);
                return !o;
              });
            }}
            title="Review comments"
          >
            <MessageSquare size={14} />
            {openCommentCount > 0 && <span className="badge-count">{openCommentCount}</span>}
          </button>

          <button
            className="btn-icon"
            disabled={!activeProject}
            title="Version history"
            aria-label="Version history"
            onClick={() => setHistoryOpen(true)}
          >
            <History size={15} />
          </button>

          <button
            className="btn-icon"
            disabled={!activeProject}
            title="Project settings"
            aria-label="Project settings"
            onClick={() => setSettingsOpen(true)}
          >
            <Settings size={15} />
          </button>

          <button
            className="btn btn-subtle"
            style={{ height: 28, padding: '0 10px', fontSize: 12 }}
            disabled={!activeProject}
            title="Share project"
            aria-label="Share project"
            onClick={() => setShareOpen(true)}
          >
            <Share2 size={13} />
            <span>Share</span>
          </button>

          {activeProject && (
            <a
              className="btn-icon"
              href={api.exportZipUrl(activeProject.id)}
              title="Export project as ZIP"
              aria-label="Export ZIP"
            >
              <Archive size={15} />
            </a>
          )}

          <button
            className="btn-icon"
            title={theme === 'dark' ? 'Switch to light theme' : 'Switch to dark theme'}
            aria-label="Toggle theme"
            onClick={() => setTheme((t) => (t === 'dark' ? 'light' : 'dark'))}
          >
            {theme === 'dark' ? <Sun size={15} /> : <Moon size={15} />}
          </button>

          {currentUser?.is_admin && (
            <button
              className="btn-icon"
              title="Admin Panel"
              aria-label="Admin Panel"
              onClick={() => {
                setAdminOpen(true);
                if (window.location.pathname !== '/admin') {
                  window.history.pushState({}, '', '/admin');
                }
              }}
            >
              <ShieldCheck size={15} />
            </button>
          )}

          <button
            className="btn-icon"
            title={currentUser ? currentUser.display_name : 'Account'}
            aria-label="Account"
            onClick={() => setAuthOpen(true)}
          >
            {currentUser ? (
              <span
                className="avatar-dot"
                style={{ background: currentUser.color, width: 22, height: 22, fontSize: 10.5 }}
              >
                {currentUser.display_name.slice(0, 1).toUpperCase()}
              </span>
            ) : (
              <UserRound size={15} />
            )}
          </button>
        </div>
      </header>

      <main className="workbench-body">
        <aside className="pane-sidebar" style={{ width: sidebarWidth }}>
          <FileTree
            files={files}
            activePath={activePath}
            mainFile={activeProject?.main_file ?? 'main.tex'}
            canEdit={canEdit}
            onSelectFile={(entry) => {
              if (!activeProject) return;
              void openFile(activeProject.id, entry.path, entry.is_binary);
            }}
            onCreateFile={async (relPath) => {
              if (!activeProject || !canEdit) return;
              try {
                await api.writeFile(activeProject.id, relPath, '');
                const list = await api.listFiles(activeProject.id);
                setFiles(list);
                setFileCache((prev) => ({ ...prev, [relPath]: '' }));
                setActivePath(relPath);
                setActiveIsBinary(false);
              } catch (err) {
                toast(err instanceof Error ? err.message : 'Failed to create file', true);
              }
            }}
            onCreateFolder={async (relPath) => {
              if (!activeProject || !canEdit) return;
              try {
                await api.createFolder(activeProject.id, relPath);
                setFiles(await api.listFiles(activeProject.id));
              } catch (err) {
                toast(err instanceof Error ? err.message : 'Failed to create folder', true);
              }
            }}
            onRename={async (from, to) => {
              if (!activeProject || !canEdit) return;
              try {
                const res = await api.renameEntry(activeProject.id, from, to);
                const list = await api.listFiles(activeProject.id);
                setFiles(list);
                const remap = (p: string): string => {
                  if (p === from) return res.path;
                  if (p.startsWith(`${from}/`)) return `${res.path}/${p.slice(from.length + 1)}`;
                  return p;
                };
                if (activePath) {
                  const nextActive = remap(activePath);
                  if (nextActive !== activePath) setActivePath(nextActive);
                }
                setFileCache((prev) => {
                  const next: Record<string, string> = {};
                  for (const [k, v] of Object.entries(prev)) {
                    next[remap(k)] = v;
                  }
                  return next;
                });
                const nextMain = res.main_file ?? remap(activeProject.main_file);
                if (nextMain !== activeProject.main_file) {
                  const updated = { ...activeProject, main_file: nextMain };
                  setActiveProject(updated);
                  setProjects((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
                }
              } catch (err) {
                toast(err instanceof Error ? err.message : 'Failed to rename entry', true);
              }
            }}
            onDelete={async (path) => {
              if (!activeProject || !canEdit) return;
              try {
                await api.deleteFile(activeProject.id, path);
                const list = await api.listFiles(activeProject.id);
                setFiles(list);
                if (activePath === path || activePath?.startsWith(`${path}/`)) {
                  const nextFile = list.find((e) => !e.is_dir);
                  if (nextFile) await openFile(activeProject.id, nextFile.path, nextFile.is_binary);
                  else setActivePath(null);
                }
              } catch (err) {
                toast(err instanceof Error ? err.message : 'Failed to delete entry', true);
              }
            }}
            onUpload={async (dropped, dir, emptyDirs) => {
              if (!activeProject || !canEdit) return;
              try {
                const res = await api.uploadFiles(activeProject.id, dropped, dir, emptyDirs);
                setFiles(await api.listFiles(activeProject.id));
                const n = res.uploaded.length;
                const d = res.created_dirs?.length ?? 0;
                if (n > 0 && dir) {
                  toast(`Uploaded ${n} file${n === 1 ? '' : 's'} into ${dir}/`);
                } else if (n > 0) {
                  toast(`Uploaded ${n} file${n === 1 ? '' : 's'}`);
                } else if (d > 0) {
                  toast(`Created ${d} folder${d === 1 ? '' : 's'}`);
                }
              } catch (err) {
                toast(err instanceof Error ? err.message : 'Upload failed', true);
              }
            }}
            onSetMainFile={async (path) => {
              if (!activeProject || !canEdit) return;
              try {
                const updated = await api.updateProject(activeProject.id, { main_file: path });
                setActiveProject(updated);
                setProjects((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
                toast(`Main file set to ${path}`);
              } catch (err) {
                toast(err instanceof Error ? err.message : 'Failed to update main file', true);
              }
            }}
          />

          <OutlinePanel
            headings={outline}
            onJump={(line) => editorRef.current?.jumpToLine(line, 1)}
          />
        </aside>

        <div
          className={`split-handle ${draggingPane === 'sidebar' ? 'dragging' : ''}`}
          onMouseDown={() => setDraggingPane('sidebar')}
        />

        <section className="pane-editor-col">
          {!activeProject ? (
            <div className="pdf-empty">
              <h3>No project open</h3>
              <p>Create a new LaTeX project or open one from your workspace.</p>
              <button className="btn btn-primary" onClick={() => setModalOpen(true)}>
                <FolderOpen size={14} />
                <span>Create or open project</span>
              </button>
            </div>
          ) : !activePath ? (
            <div className="pdf-empty">
              <h3>Select a file to edit</h3>
              <p>Choose a LaTeX source file from the left sidebar or create a new one.</p>
            </div>
          ) : activeIsBinary ? (
            <div className="binary-preview">
              {isImageActive ? (
                <img src={api.rawFileUrl(activeProject.id, activePath)} alt={activePath} />
              ) : (
                <p>Binary file preview is not supported for {activePath}.</p>
              )}
              <a
                className="btn btn-subtle"
                href={api.rawFileUrl(activeProject.id, activePath)}
                download
              >
                Download {activePath}
              </a>
            </div>
          ) : (
            <LatexEditor
              ref={editorRef}
              wsUrl={api.docWsUrl(activeProject.id, activePath)}
              filePath={activePath}
              initialContent={activeContent}
              userName={currentUser?.display_name ?? 'Author'}
              userColor={currentUser?.color ?? '#1F6E58'}
              readOnly={!canEdit}
              diagnostics={compileResult?.diagnostics ?? []}
              commentedLines={commentedLinesForActive}
              pendingJump={pendingJump}
              onJumpHandled={() => setPendingJump(null)}
              getCompletionIndex={() => completionIndexRef.current}
              onContentSnapshot={handleContentSnapshot}
              onPeersChange={setPeers}
              onSaveAndCompile={handleSaveAndCompile}
              onCompile={() => void runCompile(false)}
              onForwardSyncTex={(line, col) => void handleForwardSyncTex(line, col)}
              onRequestNewComment={(draft) => {
                setCommentDraft(draft);
                setCommentsOpen(true);
              }}
            />
          )}

          {logsOpen && (
            <div
              className={`split-handle-h ${draggingPane === 'logs' ? 'dragging' : ''}`}
              onMouseDown={() => setDraggingPane('logs')}
            />
          )}

          <LogsDrawer
            compileResult={compileResult}
            open={logsOpen}
            height={logsHeight}
            onToggleOpen={() => setLogsOpen((o) => !o)}
            onSelectDiagnostic={(d) => void jumpToDiagnostic(d)}
          />
        </section>

        <CommentsPanel
          open={commentsOpen}
          threads={comments}
          activePath={activePath}
          canEdit={canEdit}
          draft={commentDraft}
          onClose={() => setCommentsOpen(false)}
          onCancelDraft={() => setCommentDraft(null)}
          onCreate={async (draft, body) => {
            if (!activeProject) return;
            try {
              const created = await api.createComment(activeProject.id, {
                file_path: draft.filePath,
                line_start: draft.lineStart,
                line_end: draft.lineEnd,
                quote: draft.quote || undefined,
                body,
              });
              setComments((prev) => [...prev, created]);
              setCommentDraft(null);
            } catch (err) {
              toast(err instanceof Error ? err.message : 'Failed to create comment', true);
            }
          }}
          onReply={async (threadId, body) => {
            if (!activeProject) return;
            try {
              const updated = await api.replyComment(activeProject.id, threadId, body);
              setComments((prev) => prev.map((t) => (t.id === threadId ? updated : t)));
            } catch (err) {
              toast(err instanceof Error ? err.message : 'Failed to reply', true);
            }
          }}
          onToggleResolve={async (threadId, resolved) => {
            if (!activeProject) return;
            try {
              const updated = await api.setCommentResolved(activeProject.id, threadId, resolved);
              setComments((prev) => prev.map((t) => (t.id === threadId ? updated : t)));
            } catch (err) {
              toast(err instanceof Error ? err.message : 'Failed to update comment', true);
            }
          }}
          onDelete={async (threadId) => {
            if (!activeProject) return;
            try {
              await api.deleteComment(activeProject.id, threadId);
              setComments((prev) => prev.filter((t) => t.id !== threadId));
            } catch (err) {
              toast(err instanceof Error ? err.message : 'Failed to delete comment', true);
            }
          }}
          onJumpToThread={async (thread) => {
            if (!activeProject) return;
            if (thread.file_path === activePath) {
              editorRef.current?.jumpToLine(thread.line_start, 1);
            } else {
              jumpSeqRef.current += 1;
              setPendingJump({
                file: thread.file_path,
                line: thread.line_start,
                col: 1,
                seq: jumpSeqRef.current,
              });
              await openFile(activeProject.id, thread.file_path);
            }
          }}
        />

        <BibManagerPanel
          open={bibOpen}
          fileCache={fileCache}
          canEdit={canEdit}
          onClose={() => setBibOpen(false)}
          onInsertCite={(key) => {
            if (!activePath || activeIsBinary) {
              toast('Open a .tex file to insert a citation', true);
              return;
            }
            editorRef.current?.insertSnippet(`\\cite{${key}}`);
          }}
          onAppendBib={async (targetPath, bibtexBlock) => {
            if (!activeProject) return;
            const existing = fileCacheRef.current[targetPath] ?? '';
            const nextContent = existing.trim()
              ? `${existing.trimEnd()}\n\n${bibtexBlock}\n`
              : `${bibtexBlock}\n`;
            await api.writeFile(activeProject.id, targetPath, nextContent);
            setFileCache((prev) => ({ ...prev, [targetPath]: nextContent }));
            setFiles(await api.listFiles(activeProject.id));
          }}
          onToast={toast}
        />

        <div
          className={`split-handle ${draggingPane === 'pdf' ? 'dragging' : ''}`}
          onMouseDown={() => setDraggingPane('pdf')}
        />

        <section className="pane-pdf" style={{ width: pdfWidth }}>
          <PdfViewer
            pdfBytes={pdfBytes}
            pdfDownloadUrl={activeProject ? api.pdfDownloadUrl(activeProject.id) : null}
            compiling={compiling}
            highlightTarget={highlightTarget}
            onCompile={() => void runCompile(false)}
            onInverseSyncTex={(page, x, y) => void handleInverseSyncTex(page, x, y)}
          />
        </section>
      </main>

      <ProjectModal
        open={modalOpen}
        projects={projects}
        activeProjectId={activeProject?.id ?? null}
        templates={templates}
        canCreate={!currentUser?.is_guest}
        localFsEnabled={health?.local_fs_enabled}
        defaultDataDir={health?.default_data_dir}
        onClose={() => setModalOpen(false)}
        onSelectProject={(project) => void loadProject(project)}
        onCreateProject={async (name, template, compiler, sourceDir) => {
          const created = await api.createProject({
            name,
            template,
            compiler,
            source_dir: sourceDir,
          });
          setProjects((prev) => [created, ...prev]);
          await loadProject(created);
          toast(`Created "${created.name}"`);
        }}
        onDeleteProject={async (project) => {
          await api.deleteProject(project.id);
          const remaining = projects.filter((p) => p.id !== project.id);
          setProjects(remaining);
          if (activeProject?.id === project.id && remaining.length > 0) {
            await loadProject(remaining[0]);
          }
          toast(`Deleted "${project.name}"`);
        }}
      />

      <HistoryModal
        open={historyOpen}
        projectId={activeProject?.id ?? null}
        canEdit={canEdit}
        refreshSeq={historyRefreshSeq}
        onClose={() => setHistoryOpen(false)}
        onRestored={async () => {
          if (!activeProject) return;
          setFiles(await api.listFiles(activeProject.id));
          await loadPdf(activeProject.id);
        }}
        onToast={toast}
      />

      <ProjectSettingsModal
        open={settingsOpen}
        project={activeProject}
        files={files}
        health={health}
        canEdit={canEdit}
        compiling={compiling}
        onClose={() => setSettingsOpen(false)}
        onSave={async (updates) => {
          if (!activeProject) return;
          const folderChanged = updates.source_dir !== undefined;
          const updated = await api.updateProject(activeProject.id, updates);
          setActiveProject(updated);
          setProjects((prev) => prev.map((p) => (p.id === updated.id ? updated : p)));
          if (folderChanged) {
            await loadProject(updated);
            toast('Source folder updated');
          } else {
            toast('Project settings saved');
          }
        }}
        onCleanRecompile={async () => {
          await runCompile(true);
        }}
      />

      <ShareModal
        open={shareOpen}
        project={activeProject}
        canManage={canManage}
        currentUserId={currentUser?.id}
        allowGuestShare={allowGuestShare}
        onlineUserIds={onlineUserIds}
        onLeftProject={() => {
          toast('You left the project');
          void bootstrap();
        }}
        onClose={() => setShareOpen(false)}
        onToast={toast}
      />

      <AuthModal
        open={authOpen}
        currentUser={currentUser}
        authRequired={authRequired}
        allowRegister={allowRegister}
        allowGuestShare={allowGuestShare}
        pendingShareToken={pendingShareToken}
        pendingShareInfo={pendingShareInfo}
        onClose={() => setAuthOpen(false)}
        onLogin={async (email, password) => {
          const res = await api.login({ email, password });
          setAuthToken(res.token);
          if (pendingShareToken) {
            const joined = await api.joinByShareLink(pendingShareToken);
            setShareToken(null);
            setPendingShareToken(null);
            setPendingShareInfo(null);
            await bootstrap(joined.project.id);
            toast(
              `Signed in and joined "${joined.project.name}" (${joined.role === 'editor' ? 'Can edit' : 'View only'})`,
            );
          } else {
            await bootstrap();
            if (res.user.is_admin && window.location.pathname === '/admin') {
              setAdminOpen(true);
            }
            toast(`Signed in as ${res.user.display_name}`);
          }
        }}
        onRegister={async (email, displayName, password) => {
          const res = await api.register({ email, display_name: displayName, password });
          setAuthToken(res.token);
          if (pendingShareToken) {
            const joined = await api.joinByShareLink(pendingShareToken);
            setShareToken(null);
            setPendingShareToken(null);
            setPendingShareInfo(null);
            await bootstrap(joined.project.id);
            toast(
              `Joined "${joined.project.name}" (${joined.role === 'editor' ? 'Can edit' : 'View only'})`,
            );
          } else {
            await bootstrap();
            toast(`Welcome, ${res.user.display_name}`);
          }
        }}
        onGuestJoin={
          pendingShareToken && allowGuestShare
            ? async (displayName) => {
                const res = await api.joinByShareLink(pendingShareToken, displayName);
                if (res.token) setAuthToken(res.token);
                setShareToken(res.share_token);
                setPendingShareToken(null);
                setPendingShareInfo(null);
                await bootstrap(res.project.id);
                toast(`Joined "${res.project.name}" as ${displayName}`);
              }
            : undefined
        }
        onChangePassword={async (currentPassword, newPassword) => {
          const res = await api.changePassword({
            current_password: currentPassword,
            new_password: newPassword,
          });
          setAuthToken(res.token);
          setCurrentUser(res.user);
          toast('Password updated');
        }}
        onOpenAdmin={() => {
          setAdminOpen(true);
          if (window.location.pathname !== '/admin') {
            window.history.pushState({}, '', '/admin');
          }
        }}
        onLogout={() => {
          setAuthToken(null);
          setShareToken(null);
          setPendingShareToken(null);
          setPendingShareInfo(null);
          initialAutoTriggeredRef.current.clear();
          setCurrentUser(null);
          resetWorkspaceState();
          if (authRequired) {
            setAuthOpen(true);
          }
          if (window.location.pathname === '/admin') {
            window.history.replaceState({}, '', '/');
          }
          void bootstrap();
          toast('Signed out');
        }}
      />

      <AdminPanel
        open={adminOpen}
        currentUser={currentUser}
        onClose={() => {
          setAdminOpen(false);
          if (window.location.pathname === '/admin') {
            window.history.pushState({}, '', '/');
          }
        }}
        onToast={toast}
      />

      <div className="toast-container">
        {toasts.map((t) => (
          <div key={t.id} className={`toast ${t.isError ? 'error' : ''}`}>
            {t.text}
          </div>
        ))}
      </div>
    </div>
  );
}
