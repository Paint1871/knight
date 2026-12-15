import { invoke } from '@tauri-apps/api/core';
import type {
  AgentRun,
  ApiProviderConfig,
  BootstrapState,
  ChatAttachment,
  ChatSession,
  DevServerInfo,
  DiscoveredCli,
  FileDiff,
  KnightChatResponse,
  KnightSettings,
  ProjectInfo,
  SttStatus,
  UsageSnapshot,
  WorkflowPreset,
} from '../types/knight';

export async function getBootstrapState(): Promise<BootstrapState> {
  return invoke('get_bootstrap_state');
}

export async function updateSettings(settings: KnightSettings): Promise<KnightSettings> {
  return invoke('update_settings', { settings });
}

export async function listProjects(): Promise<ProjectInfo[]> {
  return invoke('list_projects');
}

export async function scanClis(): Promise<DiscoveredCli[]> {
  return invoke('scan_clis');
}

export async function saveApiProvider(provider: ApiProviderConfig): Promise<ApiProviderConfig[]> {
  return invoke('save_api_provider', { provider });
}

export async function testApiProvider(provider: ApiProviderConfig): Promise<string> {
  return invoke('test_api_provider', { provider });
}

export async function knightChat(params: {
  message: string;
  history: { role: string; content: string }[];
  attachments?: ChatAttachment[];
  provider?: string;
  model?: string;
  reasoningEffort?: string;
  activeProjectSlug?: string;
}): Promise<KnightChatResponse> {
  return invoke('knight_chat', params);
}

export async function inspectDroppedPaths(paths: string[]): Promise<ChatAttachment[]> {
  return invoke('inspect_dropped_paths', { paths });
}

export async function savePastedImage(
  bytes: number[],
  mimeType: string,
  fileName?: string
): Promise<ChatAttachment> {
  return invoke('save_pasted_image', { bytes, mimeType, fileName });
}

export async function dispatchSubagent(request: {
  role: string;
  prompt: string;
  projectSlug: string;
  provider: string;
  model: string;
  reasoningEffort?: string;
  workingDir?: string;
  attachments?: ChatAttachment[];
}): Promise<AgentRun> {
  return invoke('dispatch_subagent', { request });
}

export async function cancelSubagent(agentId: string): Promise<void> {
  return invoke('cancel_subagent', { agentId });
}

export async function listAgents(): Promise<AgentRun[]> {
  return invoke('list_agents');
}

export async function getUsageSnapshot(): Promise<UsageSnapshot> {
  return invoke('get_usage_snapshot');
}

export async function deleteUsageEntry(entryId: string): Promise<UsageSnapshot> {
  return invoke('delete_usage_entry', { entryId });
}

export async function clearUsage(params: {
  category?: string;
  projectSlug?: string;
}): Promise<UsageSnapshot> {
  return invoke('clear_usage', params);
}

export async function readProjectFile(projectSlug: string, relPath: string): Promise<string> {
  return invoke('read_project_file', { projectSlug, relPath });
}

export async function openProjectFolder(projectSlug: string): Promise<void> {
  return invoke('open_project_folder', { projectSlug });
}

export async function launchUsageDashboard(): Promise<string> {
  return invoke('launch_usage_dashboard');
}

export async function openExternalBrowser(url: string, target: 'default' | 'safari' | 'chrome' | 'edge'): Promise<void> {
  return invoke('open_external_browser', { url, target });
}

export async function openNativeWebview(url: string, title?: string): Promise<void> {
  return invoke('open_native_webview', { url, title });
}

export async function getSttStatus(): Promise<SttStatus> {
  return invoke('get_stt_status');
}

export async function setSttProvider(providerId: string): Promise<SttStatus> {
  return invoke('set_stt_provider', { providerId });
}

export async function transcribeAudio(
  audioBytes: number[],
  sampleRate = 16000,
  mimeType?: string
): Promise<{ ok: boolean; provider: string; text: string; message: string }> {
  return invoke('transcribe_audio', { audioBytes, sampleRate, mimeType });
}

export async function listSessions(): Promise<ChatSession[]> {
  return invoke('list_sessions');
}

export async function saveSession(session: ChatSession): Promise<ChatSession[]> {
  return invoke('save_session', { session });
}

export async function deleteSession(sessionId: string): Promise<ChatSession[]> {
  return invoke('delete_session', { sessionId });
}

export async function getAgentDiff(agentId: string): Promise<FileDiff[]> {
  return invoke('get_agent_diff', { agentId });
}

export async function rollbackAgentCheckpoint(agentId: string): Promise<string> {
  return invoke('rollback_agent_checkpoint', { agentId });
}

export async function startDevServer(projectSlug: string): Promise<DevServerInfo> {
  return invoke('start_dev_server', { projectSlug });
}

export async function stopDevServer(projectSlug: string): Promise<void> {
  return invoke('stop_dev_server', { projectSlug });
}

export async function listDevServers(): Promise<DevServerInfo[]> {
  return invoke('list_dev_servers');
}

export async function readProjectMemory(projectSlug: string): Promise<string> {
  return invoke('read_project_memory', { projectSlug });
}

export async function writeProjectMemory(projectSlug: string, content: string): Promise<void> {
  return invoke('write_project_memory', { projectSlug, content });
}

export async function saveWorkflowPreset(preset: WorkflowPreset): Promise<WorkflowPreset[]> {
  return invoke('save_workflow_preset', { preset });
}

export async function deleteWorkflowPreset(presetId: string): Promise<WorkflowPreset[]> {
  return invoke('delete_workflow_preset', { presetId });
}
