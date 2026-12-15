import { create } from 'zustand';
import { listen } from '@tauri-apps/api/event';
import * as api from '../lib/tauri';
import type {
  AgentRun,
  ApiProviderConfig,
  ChatAttachment,
  ChatMessage,
  ChatSession,
  ConsoleErrorEntry,
  DevServerInfo,
  DiscoveredCli,
  KnightSettings,
  NavTab,
  ProjectInfo,
  ProposedSubtask,
  SttStatus,
  UsageSnapshot,
  WorkflowPreset,
} from '../types/knight';

interface KnightStore {
  initialized: boolean;
  activeTab: NavTab;
  settings: KnightSettings | null;
  apiProviders: ApiProviderConfig[];
  presets: WorkflowPreset[];
  discoveredClis: DiscoveredCli[];
  agents: AgentRun[];
  selectedAgentId: string | null;
  projects: ProjectInfo[];
  usage: UsageSnapshot | null;
  sttStatus: SttStatus | null;
  previewPort: number;
  devServers: DevServerInfo[];

  // Browser pane
  browserOpen: boolean;
  browserUrl: string;
  browserReloadKey: number;
  autoReloadBrowser: boolean;
  consoleErrors: ConsoleErrorEntry[];

  // Command palette & sessions
  commandPaletteOpen: boolean;
  focusComposerTick: number;
  sessions: ChatSession[];
  activeSessionId: string;

  // Chat & delegation state (persisted across tab switches)
  messages: ChatMessage[];
  chatLoading: boolean;
  streamingReply: string;
  streamingStatus: string | null;
  nowTick: number;
  activeProjectSlug: string | null;
  hiddenAgentIds: Record<string, boolean>;
  taskOverrides: Record<string, { provider: string; model: string; reasoningEffort?: string }>;
  dispatchedTaskAgents: Record<string, string>;
  collapsedPlans: Record<string, boolean>;

  // Actions
  init: () => Promise<void>;
  setActiveTab: (tab: NavTab) => void;
  setSelectedAgentId: (id: string | null) => void;
  setActiveProjectSlug: (slug: string | null) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setAutoReloadBrowser: (enabled: boolean) => void;
  newSession: () => void;
  switchSession: (sessionId: string) => void;
  deleteSession: (sessionId: string) => Promise<void>;
  persistActiveSession: () => Promise<void>;
  hideAgent: (agentId: string) => void;
  unhideAgentsForProject: (projectSlug: string) => void;
  openInBrowserPane: (url: string) => void;
  closeBrowserPane: () => void;
  reloadBrowserPane: () => void;
  sendMessage: (text: string, attachments?: ChatAttachment[]) => Promise<void>;
  setTaskOverride: (
    key: string,
    val: { provider: string; model: string; reasoningEffort?: string }
  ) => void;
  togglePlanCollapsed: (msgId: string) => void;
  dispatchTask: (task: ProposedSubtask, taskKey?: string) => Promise<AgentRun>;
  dispatchAllTasks: (tasks: ProposedSubtask[], msgId?: string) => Promise<void>;
  resumePipelineFromStage: (
    tasks: ProposedSubtask[],
    msgId: string,
    fromStage: number
  ) => Promise<void>;
  cancelAgent: (agentId: string) => Promise<void>;
  startDevServer: (projectSlug: string) => Promise<void>;
  stopDevServer: (projectSlug: string) => Promise<void>;
  savePreset: (preset: WorkflowPreset) => Promise<void>;
  deletePreset: (presetId: string) => Promise<void>;
  addConsoleError: (err: Omit<ConsoleErrorEntry, 'ts'>) => void;
  clearConsoleErrors: () => void;
  refreshClis: () => Promise<void>;
  refreshProjects: () => Promise<void>;
  saveProvider: (provider: ApiProviderConfig) => Promise<void>;
  saveSettings: (settings: KnightSettings) => Promise<void>;
  openLiveUsagePage: () => Promise<void>;
  deleteUsageEntry: (entryId: string) => Promise<void>;
  clearUsage: (category?: string, projectSlug?: string) => Promise<void>;
  selectSttProvider: (providerId: string) => Promise<void>;
}

let listenersAttached = false;

function deriveSlugFromPrompt(text: string): string {
  const words = text
    .toLowerCase()
    .replace(/[^a-z0-9\s-]/g, ' ')
    .split(/\s+/)
    .filter((w) => w.length >= 2)
    .slice(0, 4);
  if (words.length > 0) {
    return words.join('-').slice(0, 36);
  }
  return `direct-${Date.now().toString(36).slice(-4)}`;
}

export const useKnightStore = create<KnightStore>((set, get) => ({
  initialized: false,
  activeTab: 'command',
  settings: null,
  apiProviders: [],
  presets: [],
  discoveredClis: [],
  agents: [],
  selectedAgentId: null,
  projects: [],
  usage: null,
  sttStatus: null,
  previewPort: 0,
  devServers: [],

  browserOpen: false,
  browserUrl: '',
  browserReloadKey: 0,
  autoReloadBrowser: true,
  consoleErrors: [],

  commandPaletteOpen: false,
  focusComposerTick: 0,
  sessions: [],
  activeSessionId: `session-${Date.now()}`,

  messages: [],
  chatLoading: false,
  streamingReply: '',
  streamingStatus: null,
  nowTick: Date.now(),
  activeProjectSlug: null,
  hiddenAgentIds: {},
  taskOverrides: {},
  dispatchedTaskAgents: {},
  collapsedPlans: {},

  init: async () => {
    try {
      const boot = await api.getBootstrapState();
      const loadedSessions = boot.sessions || [];
      const firstSession = loadedSessions[0];
      set({
        initialized: true,
        settings: boot.settings,
        apiProviders: boot.apiProviders,
        presets: boot.presets || [],
        discoveredClis: boot.discoveredClis,
        agents: boot.agents,
        usage: boot.usage,
        projects: boot.projects,
        devServers: boot.devServers || [],
        sessions: loadedSessions,
        activeSessionId: firstSession ? firstSession.id : `session-${Date.now()}`,
        messages: firstSession ? firstSession.messages : [],
        activeProjectSlug: firstSession?.activeProjectSlug ?? null,
        previewPort: boot.previewPort,
        sttStatus: boot.sttStatus,
      });

      if (!listenersAttached) {
        listenersAttached = true;

        await listen<{ agentId: string; line: string }>('knight://agent-log', (event) => {
          const { agentId, line } = event.payload;
          set((state) => ({
            agents: state.agents.map((a) =>
              a.id === agentId ? { ...a, logs: [...a.logs, line] } : a
            ),
          }));
        });

        await listen<{
          agentId: string;
          activity: string | null;
          inputTokens: number;
          cachedTokens?: number;
          outputTokens: number;
        }>('knight://agent-activity', (event) => {
          const { agentId, activity, inputTokens, cachedTokens, outputTokens } = event.payload;
          set((state) => ({
            agents: state.agents.map((a) =>
              a.id === agentId
                ? {
                    ...a,
                    currentActivity: activity ?? a.currentActivity,
                    inputTokens: inputTokens > 0 ? inputTokens : a.inputTokens,
                    cachedTokens:
                      (cachedTokens ?? 0) > 0 ? cachedTokens : a.cachedTokens,
                    outputTokens: outputTokens > 0 ? outputTokens : a.outputTokens,
                  }
                : a
            ),
          }));
        });

        await listen<AgentRun>('knight://agent-status', (event) => {
          const updated = event.payload;
          set((state) => {
            const exists = state.agents.some((a) => a.id === updated.id);
            const agents = exists
              ? state.agents.map((a) => (a.id === updated.id ? updated : a))
              : [updated, ...state.agents];
            let hiddenAgentIds = state.hiddenAgentIds;
            if (
              (updated.status === 'running' || updated.status === 'queued') &&
              hiddenAgentIds[updated.id]
            ) {
              const next = { ...hiddenAgentIds };
              delete next[updated.id];
              hiddenAgentIds = next;
            }
            return { agents, hiddenAgentIds };
          });
        });

        await listen<{ agent: AgentRun }>('knight://agent-completed', async (event) => {
          const { agent } = event.payload;
          const projects = await api.listProjects().catch(() => get().projects);
          const fallbackLabel =
            agent.status === 'completed'
              ? `${agent.role} ist fertig.`
              : `${agent.role} endete mit Status \`${agent.status}\`.`;
          const fallbackPreview =
            agent.suggestBrowser && agent.previewUrl
              ? `${fallbackLabel} Willst du das Ergebnis direkt im In-App-Browser ansehen?`
              : fallbackLabel;

          const content =
            agent.knightNote && agent.knightNote.trim().length > 0
              ? agent.knightNote
              : fallbackPreview;

          set((state) => ({
            projects,
            activeProjectSlug: agent.projectSlug || state.activeProjectSlug,
            messages: [
              ...state.messages,
              {
                id: `completed-${agent.id}-${Date.now()}`,
                role: 'assistant',
                content,
                timestamp: new Date().toISOString(),
                completedAgent: agent,
              },
            ],
          }));

          // Auto-reload In-App Browser when a matching project finishes
          const st = get();
          if (
            st.autoReloadBrowser &&
            st.browserOpen &&
            agent.projectSlug &&
            st.browserUrl.includes(`/${agent.projectSlug}/`)
          ) {
            st.reloadBrowserPane();
          }

          await get().persistActiveSession();
        });

        await listen<UsageSnapshot>('knight://usage-updated', (event) => {
          set({ usage: event.payload });
        });

        await listen<{ kind: string; text: string }>('knight://chat-stream', (event) => {
          const { kind, text } = event.payload;
          if (kind === 'reset') {
            set({ streamingReply: '', streamingStatus: null });
          } else if (kind === 'status') {
            set({ streamingStatus: text || null });
          } else if (kind === 'delta') {
            set((s) => ({
              streamingReply: s.streamingReply + text,
              streamingStatus: null,
            }));
          }
        });

        await listen<DevServerInfo>('knight://dev-server-status', (event) => {
          const info = event.payload;
          set((s) => {
            const exists = s.devServers.some((d) => d.projectSlug === info.projectSlug);
            const next = exists
              ? s.devServers.map((d) => (d.projectSlug === info.projectSlug ? info : d))
              : [...s.devServers, info];
            return { devServers: next };
          });
        });

        await listen('knight://quick-focus', () => {
          set((s) => ({
            activeTab: 'command',
            focusComposerTick: s.focusComposerTick + 1,
          }));
        });

        await listen('knight://new-session', () => {
          get().newSession();
          set((s) => ({ focusComposerTick: s.focusComposerTick + 1 }));
        });

        setInterval(() => {
          const hasActive = get().agents.some(
            (a) => a.status === 'running' || a.status === 'queued'
          );
          if (hasActive) {
            set({ nowTick: Date.now() });
          }
        }, 1000);
      }
    } catch (err) {
      console.error('Failed bootstrapping Knight:', err);
      set({ initialized: true });
    }
  },

  setActiveTab: (tab) => set({ activeTab: tab }),
  setSelectedAgentId: (id) => set({ selectedAgentId: id }),
  setActiveProjectSlug: (slug) => set({ activeProjectSlug: slug }),
  setCommandPaletteOpen: (open) => set({ commandPaletteOpen: open }),
  setAutoReloadBrowser: (enabled) => set({ autoReloadBrowser: enabled }),

  newSession: () => {
    const id = `session-${Date.now()}`;
    set({
      activeSessionId: id,
      messages: [],
      activeProjectSlug: null,
      activeTab: 'command',
    });
  },

  switchSession: (sessionId) => {
    const target = get().sessions.find((s) => s.id === sessionId);
    if (!target) return;
    set({
      activeSessionId: target.id,
      messages: target.messages || [],
      activeProjectSlug: target.activeProjectSlug ?? null,
      activeTab: 'command',
    });
  },

  deleteSession: async (sessionId) => {
    const sessions = await api.deleteSession(sessionId);
    const wasActive = get().activeSessionId === sessionId;
    if (wasActive) {
      const next = sessions[0];
      set({
        sessions,
        activeSessionId: next ? next.id : `session-${Date.now()}`,
        messages: next ? next.messages : [],
        activeProjectSlug: next?.activeProjectSlug ?? null,
      });
    } else {
      set({ sessions });
    }
  },

  persistActiveSession: async () => {
    const { activeSessionId, messages, activeProjectSlug, sessions } = get();
    if (messages.length === 0) return;
    const existing = sessions.find((s) => s.id === activeSessionId);
    const firstUserMsg = messages.find((m) => m.role === 'user');
    const title = existing?.title
      ? existing.title
      : firstUserMsg
      ? firstUserMsg.content.slice(0, 44)
      : 'Neue Session';
    const compactMessages = messages.slice(-60).map((m) =>
      m.attachments && m.attachments.length > 0
        ? {
            ...m,
            attachments: m.attachments.map((att) =>
              att.previewDataUrl && att.previewDataUrl.length > 250_000
                ? { ...att, previewDataUrl: null }
                : att
            ),
          }
        : m
    );
    const now = new Date().toISOString();
    const session: ChatSession = {
      id: activeSessionId,
      title,
      createdAt: existing?.createdAt || now,
      updatedAt: now,
      activeProjectSlug,
      messages: compactMessages,
    };
    try {
      const updated = await api.saveSession(session);
      set({ sessions: updated });
    } catch (err) {
      console.error('Failed saving session:', err);
    }
  },

  hideAgent: (agentId) =>
    set((s) => ({
      hiddenAgentIds: { ...s.hiddenAgentIds, [agentId]: true },
    })),

  unhideAgentsForProject: (projectSlug) =>
    set((s) => {
      const next = { ...s.hiddenAgentIds };
      for (const a of s.agents) {
        if (a.projectSlug === projectSlug) {
          delete next[a.id];
        }
      }
      return { hiddenAgentIds: next };
    }),

  openInBrowserPane: (url) =>
    set((state) => ({
      browserOpen: true,
      browserUrl: url,
      browserReloadKey: state.browserReloadKey + 1,
      consoleErrors: [],
    })),

  closeBrowserPane: () => set({ browserOpen: false }),

  reloadBrowserPane: () =>
    set((state) => ({ browserReloadKey: state.browserReloadKey + 1, consoleErrors: [] })),

  sendMessage: async (rawText: string, attachments?: ChatAttachment[]) => {
    const trimmed = rawText.trim();
    const cleanAttachments = attachments?.filter(Boolean) || [];
    if (!trimmed && cleanAttachments.length === 0) return;

    const text =
      trimmed ||
      (cleanAttachments.some((a) => a.kind === 'image')
        ? 'Schau dir das angehängte Bild bitte an.'
        : 'Schau dir die angehängten Dateien / Ordner bitte an.');

    const userMsg: ChatMessage = {
      id: `user-${Date.now()}`,
      role: 'user',
      content: text,
      timestamp: new Date().toISOString(),
      attachments: cleanAttachments.length > 0 ? cleanAttachments : undefined,
    };

    // Fast local slash shortcuts
    if (text === '/usage' || text.toLowerCase() === 'starte usage counter') {
      set((s) => ({ messages: [...s.messages, userMsg] }));
      await get().openLiveUsagePage();
      set((s) => ({
        messages: [
          ...s.messages,
          {
            id: `sys-${Date.now()}`,
            role: 'assistant',
            content:
              'Live Usage & Cost Counter gestartet und im In-App-Browser geöffnet (aktualisiert sich jede Sekunde).',
            timestamp: new Date().toISOString(),
          },
        ],
      }));
      return;
    }

    if (text.startsWith('/browser ')) {
      const targetUrl = text.slice(9).trim();
      const normalized =
        targetUrl.startsWith('http://') || targetUrl.startsWith('https://')
          ? targetUrl
          : `https://${targetUrl}`;
      set((s) => ({ messages: [...s.messages, userMsg] }));
      get().openInBrowserPane(normalized);
      return;
    }

    if (text === '/providers') {
      set((s) => ({ messages: [...s.messages, userMsg], activeTab: 'providers' }));
      return;
    }

    // Direct 1:1 Sub-Agent pass-through mode (bypasses Knight LLM planner)
    const curSettings = get().settings;
    if (curSettings?.knightMode === 'direct') {
      const folderAtt = cleanAttachments.find((a) => a.kind === 'folder');
      const activeSlug = get().activeProjectSlug;
      const workingDir = !activeSlug && folderAtt ? folderAtt.path : undefined;
      const projectSlug = activeSlug || folderAtt?.name || deriveSlugFromPrompt(text);
      const model = curSettings.defaultAgentModel || 'opus';

      set((s) => ({
        messages: [...s.messages, userMsg],
        chatLoading: true,
        streamingReply: '',
        streamingStatus: `Starte ${model} direkt...`,
      }));

      try {
        const agent = await get().dispatchTask({
          role: 'Direct Agent',
          prompt: text,
          projectSlug,
          provider: curSettings.defaultAgentProvider || 'claude',
          model,
          reasoningEffort: curSettings.defaultAgentReasoningEffort || undefined,
          workingDir,
          attachments: cleanAttachments.length > 0 ? cleanAttachments : undefined,
        });

        set((s) => ({
          chatLoading: false,
          streamingReply: '',
          streamingStatus: null,
          activeProjectSlug: agent.projectSlug || s.activeProjectSlug,
          messages: [
            ...s.messages,
            {
              id: `direct-${Date.now()}`,
              role: 'assistant',
              content: `Direkt an \`${agent.model}\` weitergegeben (\`${agent.projectSlug}\`).`,
              timestamp: new Date().toISOString(),
            },
          ],
        }));
        await get().persistActiveSession();
      } catch (err) {
        set((s) => ({
          chatLoading: false,
          streamingReply: '',
          streamingStatus: null,
          messages: [
            ...s.messages,
            {
              id: `err-${Date.now()}`,
              role: 'assistant',
              content: `Fehler beim direkten Start: ${String(err)}`,
              timestamp: new Date().toISOString(),
            },
          ],
        }));
        await get().persistActiveSession();
      }
      return;
    }

    const history = get()
      .messages.filter((m) => m.role === 'user' || m.role === 'assistant')
      .slice(-10)
      .map((m) => ({ role: m.role, content: m.content }));

    set((s) => ({
      messages: [...s.messages, userMsg],
      chatLoading: true,
      streamingReply: '',
      streamingStatus: 'Knight denkt nach...',
    }));

    try {
      const activeSlug = get().activeProjectSlug || undefined;
      const res = await api.knightChat({
        message: text,
        history,
        attachments: cleanAttachments.length > 0 ? cleanAttachments : undefined,
        activeProjectSlug: activeSlug,
      });

      const firstTaskSlug = res.proposedTasks?.[0]?.projectSlug;

      const assistantMsg: ChatMessage = {
        id: `knight-${Date.now()}`,
        role: 'assistant',
        content: res.reply,
        timestamp: new Date().toISOString(),
        proposedTasks: res.proposedTasks,
        meta: {
          tokens: res.inputTokens + res.outputTokens,
          durationMs: res.durationMs,
          costUsd: res.estimatedCostUsd,
        },
      };

      set((s) => ({
        messages: [...s.messages, assistantMsg],
        chatLoading: false,
        streamingReply: '',
        streamingStatus: null,
        activeProjectSlug: firstTaskSlug || s.activeProjectSlug,
      }));

      await get().persistActiveSession();

      for (const action of res.actions) {
        if (action.kind === 'open_usage_counter') {
          await get().openLiveUsagePage();
        } else if (action.kind === 'open_browser' && action.url) {
          get().openInBrowserPane(action.url);
        }
      }

      if (get().settings?.autoDispatch && res.proposedTasks.length > 0) {
        const settings = get().settings;
        const resolved = res.proposedTasks.map((t) => ({
          ...t,
          provider: t.provider || settings?.defaultAgentProvider || 'claude',
          model: t.model || settings?.defaultAgentModel || 'opus',
          reasoningEffort:
            t.reasoningEffort || settings?.defaultAgentReasoningEffort || undefined,
        }));
        await get().dispatchAllTasks(resolved, assistantMsg.id);
      }
    } catch (err) {
      set((s) => ({
        chatLoading: false,
        streamingReply: '',
        streamingStatus: null,
        messages: [
          ...s.messages,
          {
            id: `err-${Date.now()}`,
            role: 'assistant',
            content: `Fehler beim Orchestrieren: ${String(err)}`,
            timestamp: new Date().toISOString(),
          },
        ],
      }));
      await get().persistActiveSession();
    }
  },

  setTaskOverride: (key, val) =>
    set((s) => ({
      taskOverrides: { ...s.taskOverrides, [key]: val },
    })),

  togglePlanCollapsed: (msgId) =>
    set((s) => ({
      collapsedPlans: { ...s.collapsedPlans, [msgId]: !s.collapsedPlans[msgId] },
    })),

  dispatchTask: async (task, taskKey) => {
    const settings = get().settings;
    const provider = task.provider || settings?.defaultAgentProvider || 'claude';
    const model = task.model || settings?.defaultAgentModel || 'opus';
    const reasoningEffort =
      task.reasoningEffort || settings?.defaultAgentReasoningEffort || undefined;
    const agent = await api.dispatchSubagent({
      role: task.role,
      prompt: task.prompt,
      projectSlug: task.projectSlug,
      provider,
      model,
      reasoningEffort,
      workingDir: task.workingDir,
      attachments: task.attachments,
    });
    set((s) => ({
      selectedAgentId: agent.id,
      activeProjectSlug: agent.projectSlug || s.activeProjectSlug,
      dispatchedTaskAgents: taskKey
        ? { ...s.dispatchedTaskAgents, [taskKey]: agent.id }
        : s.dispatchedTaskAgents,
    }));
    return agent;
  },

  dispatchAllTasks: async (tasks, msgId) => {
    if (msgId) {
      set((s) => ({
        collapsedPlans: { ...s.collapsedPlans, [msgId]: true },
      }));
    }

    const stageMap = new Map<number, { task: ProposedSubtask; idx: number }[]>();
    tasks.forEach((task, idx) => {
      const stage = task.stage ?? 1;
      const list = stageMap.get(stage) || [];
      list.push({ task, idx });
      stageMap.set(stage, list);
    });

    const sortedStages = Array.from(stageMap.keys()).sort((a, b) => a - b);

    for (let sIdx = 0; sIdx < sortedStages.length; sIdx++) {
      const stageNum = sortedStages[sIdx];
      const group = stageMap.get(stageNum) || [];
      const launched = await Promise.all(
        group.map(({ task, idx }) => {
          const taskKey = msgId ? `${msgId}-${idx}` : undefined;
          return get().dispatchTask(task, taskKey);
        })
      );

      // If there are subsequent pipeline stages, wait for current stage agents to finish
      if (sIdx < sortedStages.length - 1 && launched.length > 0) {
        const ids = launched.map((a) => a.id);
        await new Promise<void>((resolve) => {
          const timer = window.setInterval(() => {
            const current = get().agents;
            const allTerminal = ids.every((id) => {
              const found = current.find((a) => a.id === id);
              return (
                found &&
                found.status !== 'running' &&
                found.status !== 'queued'
              );
            });
            if (allTerminal) {
              window.clearInterval(timer);
              resolve();
            }
          }, 400);
        });

        const failedAny = ids.some((id) => {
          const found = get().agents.find((a) => a.id === id);
          return found && found.status !== 'completed';
        });
        if (failedAny) {
          break;
        }
      }
    }
  },

  resumePipelineFromStage: async (tasks, msgId, fromStage) => {
    const resumePrefix =
      'Fortsetzung nach Unterbrechung: Prüfe zuerst die bereits vorhandenen Dateien im Projektordner und stelle nur noch die fehlenden bzw. fehlerhaften Teile sauber fertig.\n\n';
    const stageMap = new Map<number, { task: ProposedSubtask; idx: number }[]>();
    tasks.forEach((task, idx) => {
      const stage = task.stage ?? 1;
      if (stage < fromStage) return;
      const list = stageMap.get(stage) || [];
      list.push({ task, idx });
      stageMap.set(stage, list);
    });

    const sortedStages = Array.from(stageMap.keys()).sort((a, b) => a - b);

    for (let sIdx = 0; sIdx < sortedStages.length; sIdx++) {
      const stageNum = sortedStages[sIdx];
      const group = stageMap.get(stageNum) || [];
      const { dispatchedTaskAgents, agents, taskOverrides, settings } = get();

      const launched: AgentRun[] = [];
      const toLaunch: { task: ProposedSubtask; idx: number }[] = [];

      for (const item of group) {
        const key = `${msgId}-${item.idx}`;
        const existingId = dispatchedTaskAgents[key];
        const existing = existingId ? agents.find((a) => a.id === existingId) : undefined;
        if (existing && existing.status === 'completed') {
          continue;
        }
        const ov = taskOverrides[key];
        const wasInterrupted =
          existing &&
          (existing.status === 'failed' ||
            existing.status === 'cancelled' ||
            existing.status === 'running');
        const nextTask: ProposedSubtask = {
          ...item.task,
          provider: ov?.provider || item.task.provider || settings?.defaultAgentProvider,
          model: ov?.model || item.task.model || settings?.defaultAgentModel,
          reasoningEffort:
            ov?.reasoningEffort ||
            item.task.reasoningEffort ||
            settings?.defaultAgentReasoningEffort ||
            undefined,
          prompt:
            wasInterrupted && !item.task.prompt.startsWith('Fortsetzung nach Unterbrechung')
              ? `${resumePrefix}${item.task.prompt}`
              : item.task.prompt,
        };
        toLaunch.push({ task: nextTask, idx: item.idx });
      }

      if (toLaunch.length > 0) {
        const res = await Promise.all(
          toLaunch.map(({ task, idx }) => get().dispatchTask(task, `${msgId}-${idx}`))
        );
        launched.push(...res);
      }

      if (sIdx < sortedStages.length - 1 && launched.length > 0) {
        const ids = launched.map((a) => a.id);
        await new Promise<void>((resolve) => {
          const timer = window.setInterval(() => {
            const current = get().agents;
            const allTerminal = ids.every((id) => {
              const found = current.find((a) => a.id === id);
              return (
                found &&
                found.status !== 'running' &&
                found.status !== 'queued'
              );
            });
            if (allTerminal) {
              window.clearInterval(timer);
              resolve();
            }
          }, 400);
        });

        const failedAny = ids.some((id) => {
          const found = get().agents.find((a) => a.id === id);
          return found && found.status !== 'completed';
        });
        if (failedAny) break;
      }
    }
  },

  cancelAgent: async (agentId) => {
    await api.cancelSubagent(agentId);
  },

  startDevServer: async (projectSlug) => {
    const info = await api.startDevServer(projectSlug);
    set((s) => {
      const exists = s.devServers.some((d) => d.projectSlug === info.projectSlug);
      const devServers = exists
        ? s.devServers.map((d) => (d.projectSlug === info.projectSlug ? info : d))
        : [...s.devServers, info];
      return { devServers };
    });
    if (info.url) {
      get().openInBrowserPane(info.url);
    }
  },

  stopDevServer: async (projectSlug) => {
    await api.stopDevServer(projectSlug);
    set((s) => ({
      devServers: s.devServers.map((d) =>
        d.projectSlug === projectSlug ? { ...d, running: false } : d
      ),
    }));
  },

  savePreset: async (preset) => {
    const presets = await api.saveWorkflowPreset(preset);
    set({ presets });
  },

  deletePreset: async (presetId) => {
    const presets = await api.deleteWorkflowPreset(presetId);
    set({ presets });
  },

  addConsoleError: (err) =>
    set((s) => {
      const last = s.consoleErrors[s.consoleErrors.length - 1];
      if (last && last.message === err.message) return s;
      return {
        consoleErrors: [...s.consoleErrors.slice(-14), { ...err, ts: Date.now() }],
      };
    }),

  clearConsoleErrors: () => set({ consoleErrors: [] }),

  refreshClis: async () => {
    const clis = await api.scanClis();
    set({ discoveredClis: clis });
  },

  refreshProjects: async () => {
    const projects = await api.listProjects();
    set({ projects });
  },

  saveProvider: async (provider) => {
    const updated = await api.saveApiProvider(provider);
    const sttStatus = await api.getSttStatus().catch(() => get().sttStatus);
    set({ apiProviders: updated, sttStatus });
  },

  saveSettings: async (settings) => {
    const saved = await api.updateSettings(settings);
    const projects = await api.listProjects();
    set({ settings: saved, projects });
  },

  openLiveUsagePage: async () => {
    const url = await api.launchUsageDashboard();
    get().openInBrowserPane(url);
  },

  deleteUsageEntry: async (entryId) => {
    const usage = await api.deleteUsageEntry(entryId);
    set({ usage });
  },

  clearUsage: async (category, projectSlug) => {
    const usage = await api.clearUsage({ category, projectSlug });
    set({ usage });
  },

  selectSttProvider: async (providerId) => {
    const status = await api.setSttProvider(providerId);
    const settings = get().settings;
    set({
      sttStatus: status,
      settings: settings ? { ...settings, sttProvider: providerId } : settings,
    });
  },
}));
