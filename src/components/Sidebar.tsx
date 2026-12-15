import { useState } from 'react';
import {
  Activity,
  BookOpen,
  Bot,
  ChevronRight,
  Command,
  Cpu,
  FileCode2,
  FolderOpen,
  Globe,
  Loader2,
  MessageSquare,
  Play,
  Plus,
  RefreshCw,
  Search,
  Settings,
  Square,
  X,
} from 'lucide-react';
import { openProjectFolder, readProjectFile } from '../lib/tauri';
import { useKnightStore } from '../store/knightStore';
import type { NavTab } from '../types/knight';
import { FilePreviewModal } from './FilePreviewModal';
import { ProjectMemoryModal } from './ProjectMemoryModal';

const NAV_ITEMS: { id: NavTab; label: string; icon: typeof Command }[] = [
  { id: 'command', label: 'Command', icon: Command },
  { id: 'agents', label: 'Agents', icon: Bot },
  { id: 'providers', label: 'Providers', icon: Cpu },
  { id: 'usage', label: 'Usage', icon: Activity },
  { id: 'settings', label: 'Settings', icon: Settings },
];

export function Sidebar() {
  const {
    activeTab,
    setActiveTab,
    agents,
    projects,
    refreshProjects,
    openInBrowserPane,
    activeProjectSlug,
    setActiveProjectSlug,
    setSelectedAgentId,
    previewPort,
    hiddenAgentIds,
    hideAgent,
    unhideAgentsForProject,
    sessions,
    activeSessionId,
    newSession,
    switchSession,
    deleteSession,
    setCommandPaletteOpen,
    devServers,
    startDevServer,
    stopDevServer,
  } = useKnightStore();

  const [expandedProjects, setExpandedProjects] = useState<Record<string, boolean>>({});
  const [startingDevSlug, setStartingDevSlug] = useState<string | null>(null);
  const [memorySlug, setMemorySlug] = useState<string | null>(null);
  const [previewFile, setPreviewFile] = useState<{
    slug: string;
    relPath: string;
    content: string;
  } | null>(null);

  const runningCount = agents.filter(
    (a) => a.status === 'running' || a.status === 'queued'
  ).length;

  const toggleExpand = (slug: string) => {
    setExpandedProjects((prev) => ({ ...prev, [slug]: !prev[slug] }));
    setActiveProjectSlug(slug);
  };

  const handleOpenFile = async (slug: string, relPath: string) => {
    if (relPath.toLowerCase().endsWith('.html') && previewPort > 0) {
      openInBrowserPane(`http://127.0.0.1:${previewPort}/${slug}/${relPath}`);
      return;
    }
    try {
      const content = await readProjectFile(slug, relPath);
      setPreviewFile({ slug, relPath, content });
    } catch (err) {
      setPreviewFile({
        slug,
        relPath,
        content: `Fehler beim Lesen der Datei: ${String(err)}`,
      });
    }
  };

  return (
    <>
      <aside className="w-[252px] shrink-0 h-full bg-[#09090b] border-r border-white/[0.08] flex flex-col select-none">
        {/* macOS traffic light safe drag strip */}
        <div data-tauri-drag-region className="h-9 shrink-0" />

        {/* Knight Brand Row */}
        <div
          data-tauri-drag-region
          className="px-4 pb-3 flex items-center justify-between"
        >
          <div className="flex items-center gap-2.5">
            <img
              src="/knight-logo.png"
              alt="Knight"
              className="w-6 h-6 rounded-md object-cover knight-orb-subtle border border-white/15"
            />
            <span className="text-[13px] font-semibold tracking-[0.06em] text-white uppercase">
              Knight
            </span>
          </div>
          {runningCount > 0 ? (
            <span className="text-[11px] font-mono px-2 py-0.5 rounded-full bg-white/10 text-white border border-white/15">
              {runningCount} live
            </span>
          ) : (
            <button
              type="button"
              onClick={() => setCommandPaletteOpen(true)}
              title="Suche / Command Palette (⌘K)"
              className="p-1.5 rounded-md text-zinc-500 hover:text-zinc-200 hover:bg-white/[0.05] transition"
            >
              <Search className="w-3.5 h-3.5" />
            </button>
          )}
        </div>

        {/* Primary Navigation */}
        <nav className="px-2.5 pt-2 space-y-0.5">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                onClick={() => setActiveTab(item.id)}
                className={`w-full flex items-center justify-between px-3 py-2 rounded-lg text-[13px] transition-colors ${
                  active
                    ? 'bg-white/[0.08] text-white font-medium border border-white/[0.08]'
                    : 'text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.04] border border-transparent'
                }`}
              >
                <span className="flex items-center gap-2.5">
                  <Icon className="w-4 h-4 stroke-[1.75]" />
                  {item.label}
                </span>
                {item.id === 'agents' && runningCount > 0 && (
                  <span className="w-1.5 h-1.5 rounded-full bg-white knight-orb-subtle" />
                )}
              </button>
            );
          })}
        </nav>

        {/* Saved Chat Sessions */}
        <div className="mt-4 px-2.5">
          <div className="flex items-center justify-between px-1.5 mb-1.5">
            <span className="text-[11px] uppercase tracking-[0.08em] text-zinc-500 font-medium">
              Chats
            </span>
            <button
              type="button"
              onClick={() => newSession()}
              title="Neuer Chat (⌘N)"
              className="p-1 text-zinc-500 hover:text-zinc-200 rounded transition-colors"
            >
              <Plus className="w-3.5 h-3.5" />
            </button>
          </div>
          {sessions.length === 0 ? (
            <div className="px-2 py-1 text-[11.5px] text-zinc-600">
              Keine gespeicherten Chats
            </div>
          ) : (
            <div className="space-y-0.5 max-h-32 overflow-y-auto pr-0.5">
              {sessions.slice(0, 8).map((s) => {
                const isActive = s.id === activeSessionId;
                return (
                  <div
                    key={s.id}
                    className={`group/chat flex items-center gap-1 rounded-lg pr-1 transition ${
                      isActive ? 'bg-white/[0.07]' : 'hover:bg-white/[0.04]'
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => switchSession(s.id)}
                      className="flex-1 min-w-0 text-left px-2 py-1.5 flex items-center gap-2"
                    >
                      <MessageSquare className="w-3 h-3 text-zinc-500 shrink-0" />
                      <span
                        className={`text-[12px] truncate ${
                          isActive ? 'text-white font-medium' : 'text-zinc-400'
                        }`}
                      >
                        {s.title}
                      </span>
                    </button>
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        deleteSession(s.id);
                      }}
                      title="Chat löschen"
                      className="opacity-0 group-hover/chat:opacity-100 p-0.5 rounded text-zinc-500 hover:text-white hover:bg-white/10 transition shrink-0"
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Expandable Knight Projects */}
        <div className="mt-5 flex-1 min-h-0 flex flex-col px-2.5">
          <div className="flex items-center justify-between px-1.5 mb-2">
            <span className="text-[11px] uppercase tracking-[0.08em] text-zinc-500 font-medium">
              Knight Projects
            </span>
            <button
              onClick={() => refreshProjects()}
              title="Projekte neu laden"
              className="p-1 text-zinc-500 hover:text-zinc-200 rounded transition-colors"
            >
              <RefreshCw className="w-3 h-3" />
            </button>
          </div>

          <div className="flex-1 overflow-y-auto space-y-1 pr-0.5">
            {projects.length === 0 ? (
              <div className="px-2.5 py-2 text-[12px] text-zinc-600">
                Keine Projekte
              </div>
            ) : (
              projects.map((p) => {
                const projectAgents = agents.filter((a) => a.projectSlug === p.slug);
                const visibleAgents = projectAgents.filter(
                  (a) =>
                    !hiddenAgentIds[a.id] ||
                    a.status === 'running' ||
                    a.status === 'queued'
                );
                const hiddenCount = projectAgents.length - visibleAgents.length;
                const activeProjAgents = projectAgents.filter(
                  (a) => a.status === 'running' || a.status === 'queued'
                ).length;
                const isExpanded = !!expandedProjects[p.slug];
                const isFocused = activeProjectSlug === p.slug;
                const devSrv = devServers.find((d) => d.projectSlug === p.slug && d.running);
                const isStartingDev = startingDevSlug === p.slug;

                return (
                  <div key={p.slug} className="space-y-0.5">
                    <div
                      className={`group flex items-center justify-between px-2 py-1.5 rounded-lg border transition-colors ${
                        isFocused
                          ? 'bg-white/[0.06] border-white/[0.09]'
                          : 'border-transparent hover:bg-white/[0.04]'
                      }`}
                    >
                      <button
                        type="button"
                        onClick={() => toggleExpand(p.slug)}
                        className="flex items-center gap-1.5 min-w-0 flex-1 text-left"
                      >
                        <ChevronRight
                          className={`w-3.5 h-3.5 text-zinc-500 shrink-0 transition-transform ${
                            isExpanded ? 'rotate-90 text-zinc-300' : ''
                          }`}
                        />
                        <span
                          className={`text-[12.5px] truncate font-mono ${
                            isFocused ? 'text-white' : 'text-zinc-300'
                          }`}
                        >
                          {p.slug}
                        </span>
                        {activeProjAgents > 0 && (
                          <span className="w-1.5 h-1.5 rounded-full bg-white knight-orb-subtle animate-pulse shrink-0" />
                        )}
                      </button>

                      <div className="flex items-center gap-0.5 shrink-0">
                        <button
                          type="button"
                          onClick={() => setMemorySlug(p.slug)}
                          title="Projekt-Memory (KNIGHT.md)"
                          className="opacity-0 group-hover:opacity-100 p-1 rounded hover:bg-white/10 text-zinc-400 hover:text-white transition"
                        >
                          <BookOpen className="w-3 h-3" />
                        </button>
                        {p.hasPackageJson && (
                          <button
                            type="button"
                            disabled={isStartingDev}
                            onClick={async () => {
                              if (devSrv) {
                                await stopDevServer(p.slug);
                              } else {
                                setStartingDevSlug(p.slug);
                                try {
                                  await startDevServer(p.slug);
                                } catch (err) {
                                  console.error(err);
                                } finally {
                                  setStartingDevSlug(null);
                                }
                              }
                            }}
                            title={
                              devSrv
                                ? `Dev-Server stoppen (${devSrv.url || devSrv.command})`
                                : 'Dev-Server starten & im Browser öffnen'
                            }
                            className={`p-1 rounded hover:bg-white/10 transition ${
                              devSrv
                                ? 'text-white opacity-100'
                                : 'opacity-0 group-hover:opacity-100 text-zinc-400 hover:text-white'
                            }`}
                          >
                            {isStartingDev ? (
                              <Loader2 className="w-3 h-3 animate-spin" />
                            ) : devSrv ? (
                              <Square className="w-3 h-3 fill-current" />
                            ) : (
                              <Play className="w-3 h-3" />
                            )}
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => openProjectFolder(p.slug).catch(console.error)}
                          title="Ordner öffnen"
                          className="opacity-0 group-hover:opacity-100 p-1 rounded hover:bg-white/10 text-zinc-400 hover:text-white transition"
                        >
                          <FolderOpen className="w-3 h-3" />
                        </button>
                        {(devSrv?.url || p.previewUrl) && (
                          <button
                            type="button"
                            onClick={() => openInBrowserPane((devSrv?.url || p.previewUrl)!)}
                            title="Im In-App-Browser öffnen"
                            className="opacity-0 group-hover:opacity-100 p-1 rounded hover:bg-white/10 text-zinc-400 hover:text-white transition"
                          >
                            <Globe className="w-3 h-3" />
                          </button>
                        )}
                      </div>
                    </div>

                    {isExpanded && (
                      <div className="ml-4 pl-2.5 border-l border-white/[0.08] py-1 space-y-2">
                        {/* Project Agents */}
                        {(visibleAgents.length > 0 || hiddenCount > 0) && (
                          <div className="space-y-0.5">
                            <div className="px-1.5 flex items-center justify-between text-[10px] uppercase tracking-[0.08em] text-zinc-500">
                              <span>Agents ({visibleAgents.length})</span>
                              {hiddenCount > 0 && (
                                <button
                                  type="button"
                                  onClick={() => unhideAgentsForProject(p.slug)}
                                  className="normal-case tracking-normal text-[10px] text-zinc-500 hover:text-zinc-200 transition"
                                >
                                  +{hiddenCount} zeigen
                                </button>
                              )}
                            </div>
                            {visibleAgents.map((a) => {
                              const isRunning =
                                a.status === 'running' || a.status === 'queued';
                              return (
                                <div
                                  key={a.id}
                                  className="group/agent flex items-center gap-1 rounded-md hover:bg-white/[0.05] pr-1 transition"
                                >
                                  <button
                                    type="button"
                                    onClick={() => {
                                      setSelectedAgentId(a.id);
                                      setActiveTab('agents');
                                    }}
                                    className="flex-1 min-w-0 text-left px-1.5 py-1 flex items-center justify-between gap-2"
                                  >
                                    <span className="flex flex-col min-w-0">
                                      <span className="flex items-center gap-1.5 min-w-0">
                                        <span
                                          className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                                            isRunning
                                              ? 'bg-white animate-pulse'
                                              : a.status === 'completed'
                                              ? 'bg-zinc-400'
                                              : 'bg-zinc-600'
                                          }`}
                                        />
                                        <span className="text-[11.5px] text-zinc-300 truncate">
                                          {a.role}
                                        </span>
                                      </span>
                                      {isRunning && a.currentActivity && (
                                        <span className="pl-3 text-[10px] font-mono text-zinc-500 truncate">
                                          {a.currentActivity}
                                        </span>
                                      )}
                                    </span>
                                    <span className="text-[10px] font-mono text-zinc-500 shrink-0">
                                      {a.model}
                                    </span>
                                  </button>
                                  {!isRunning && (
                                    <button
                                      type="button"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        hideAgent(a.id);
                                      }}
                                      title="Agent ausblenden"
                                      className="opacity-0 group-hover/agent:opacity-100 p-0.5 rounded text-zinc-500 hover:text-white hover:bg-white/10 transition shrink-0"
                                    >
                                      <X className="w-3 h-3" />
                                    </button>
                                  )}
                                </div>
                              );
                            })}
                          </div>
                        )}

                        {/* Project Files */}
                        <div className="space-y-0.5">
                          <div className="px-1.5 text-[10px] uppercase tracking-[0.08em] text-zinc-500">
                            Dateien ({p.files?.length ?? 0})
                          </div>
                          {!p.files || p.files.length === 0 ? (
                            <div className="px-1.5 py-0.5 text-[11px] text-zinc-600">
                              Ordner ist leer
                            </div>
                          ) : (
                            p.files.map((file) => (
                              <button
                                key={file}
                                type="button"
                                onClick={() => handleOpenFile(p.slug, file)}
                                className="w-full text-left px-1.5 py-1 rounded-md hover:bg-white/[0.05] flex items-center gap-1.5 text-[11.5px] font-mono text-zinc-400 hover:text-white transition"
                              >
                                <FileCode2 className="w-3 h-3 shrink-0 text-zinc-500" />
                                <span className="truncate">{file}</span>
                              </button>
                            ))
                          )}
                        </div>
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </div>
      </aside>

      {previewFile && (
        <FilePreviewModal
          projectSlug={previewFile.slug}
          relPath={previewFile.relPath}
          content={previewFile.content}
          onClose={() => setPreviewFile(null)}
        />
      )}

      {memorySlug && (
        <ProjectMemoryModal
          projectSlug={memorySlug}
          onClose={() => setMemorySlug(null)}
        />
      )}
    </>
  );
}
