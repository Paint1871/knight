export type NavTab = 'command' | 'agents' | 'providers' | 'usage' | 'settings';

export type ProviderKind = 'openai_compat' | 'anthropic' | 'google';

export interface KnightSettings {
  projectsRoot: string;
  knightProvider: string;
  knightModel: string;
  knightReasoningEffort?: string | null;
  defaultAgentProvider: string;
  defaultAgentModel: string;
  defaultAgentReasoningEffort?: string | null;
  autoApproveCliEdits: boolean;
  autoDispatch?: boolean;
  notificationsEnabled?: boolean;
  sttProvider: string;
  knightMode?: 'orchestrator' | 'direct';
}

export interface ApiProviderConfig {
  id: string;
  name: string;
  kind: ProviderKind;
  baseUrl: string;
  apiKey: string;
  models: string[];
  enabled: boolean;
}

export interface CliModelOption {
  id: string;
  label: string;
}

export interface DiscoveredCli {
  id: string;
  name: string;
  binaryPath: string | null;
  available: boolean;
  version: string | null;
  defaultModels: string[];
  models: CliModelOption[];
}

export type AgentStatus = 'queued' | 'running' | 'completed' | 'failed' | 'cancelled';

export interface AgentRun {
  id: string;
  role: string;
  prompt: string;
  provider: string;
  model: string;
  projectSlug: string;
  projectDir: string;
  status: AgentStatus;
  logs: string[];
  summary: string | null;
  previewUrl: string | null;
  createdFiles?: string[];
  modifiedFiles?: string[];
  currentActivity?: string | null;
  knightNote?: string | null;
  startedAt: string;
  finishedAt: string | null;
  durationMs: number;
  inputTokens: number;
  cachedTokens?: number;
  outputTokens: number;
  estimatedCostUsd: number;
  suggestedBrowser?: boolean;
  suggestBrowser?: boolean;
  checkpointId?: string | null;
  rolledBack?: boolean;
}

export interface UsageEntry {
  id: string;
  label: string;
  provider: string;
  model: string;
  category: string;
  projectSlug?: string | null;
  inputTokens: number;
  cachedTokens?: number;
  outputTokens: number;
  durationMs: number;
  tokensPerSecond: number;
  estimatedCostUsd: number;
  startedAt: string;
  status: string;
}

export interface UsageSnapshot {
  updatedAt: string;
  totalInputTokens: number;
  totalCachedTokens?: number;
  totalOutputTokens: number;
  totalTokens: number;
  totalDurationMs: number;
  averageTokensPerSecond: number;
  totalEstimatedCostUsd: number;
  activeCount: number;
  entries: UsageEntry[];
}

export interface ProjectInfo {
  slug: string;
  path: string;
  hasIndexHtml: boolean;
  hasPackageJson?: boolean;
  hasMemory?: boolean;
  previewUrl: string | null;
  files: string[];
  modifiedAt: string | null;
}

export interface WorkflowPreset {
  id: string;
  name: string;
  description: string;
  promptTemplate: string;
  provider?: string | null;
  model?: string | null;
  reasoningEffort?: string | null;
}

export interface DevServerInfo {
  projectSlug: string;
  url: string | null;
  command: string;
  running: boolean;
  logs: string[];
}

export interface DiffLine {
  kind: 'add' | 'del' | 'ctx';
  text: string;
}

export interface FileDiff {
  path: string;
  status: 'added' | 'modified' | 'deleted';
  additions: number;
  deletions: number;
  lines: DiffLine[];
}

export interface ConsoleErrorEntry {
  message: string;
  source?: string;
  line?: number | null;
  ts: number;
}

export interface SttProviderInfo {
  id: string;
  name: string;
  status: string;
  description: string;
}

export interface SttStatus {
  activeProvider: string;
  ready: boolean;
  message: string;
  availableProviders: SttProviderInfo[];
}

export interface ChatSession {
  id: string;
  title: string;
  createdAt: string;
  updatedAt: string;
  activeProjectSlug?: string | null;
  messages: ChatMessage[];
}

export interface BootstrapState {
  settings: KnightSettings;
  apiProviders: ApiProviderConfig[];
  presets: WorkflowPreset[];
  discoveredClis: DiscoveredCli[];
  agents: AgentRun[];
  usage: UsageSnapshot;
  projects: ProjectInfo[];
  sessions: ChatSession[];
  devServers: DevServerInfo[];
  previewPort: number;
  sttStatus: SttStatus;
}

export interface ChatAttachment {
  id: string;
  kind: 'folder' | 'image' | 'file';
  name: string;
  path: string;
  mimeType?: string | null;
  previewDataUrl?: string | null;
  filesPreview: string[];
  sizeBytes?: number | null;
}

export interface ProposedSubtask {
  role: string;
  prompt: string;
  projectSlug: string;
  provider?: string;
  model?: string;
  reasoningEffort?: string;
  stage?: number;
  workingDir?: string;
  attachments?: ChatAttachment[];
}

export interface KnightAction {
  kind: string;
  url?: string;
  label?: string;
}

export interface KnightChatResponse {
  reply: string;
  proposedTasks: ProposedSubtask[];
  actions: KnightAction[];
  inputTokens: number;
  cachedTokens?: number;
  outputTokens: number;
  durationMs: number;
  estimatedCostUsd: number;
}

export interface ChatMessage {
  id: string;
  role: 'user' | 'assistant' | 'system';
  content: string;
  timestamp: string;
  attachments?: ChatAttachment[];
  proposedTasks?: ProposedSubtask[];
  completedAgent?: AgentRun;
  meta?: {
    tokens?: number;
    durationMs?: number;
    costUsd?: number;
  };
}
