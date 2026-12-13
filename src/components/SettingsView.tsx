import { useEffect, useState } from 'react';
import { Bell, Check, FolderRoot, Mic, Shield, Zap } from 'lucide-react';
import { useKnightStore } from '../store/knightStore';
import { ModelPicker } from './ModelPicker';

export function SettingsView() {
  const { settings, saveSettings, sttStatus, selectSttProvider } = useKnightStore();

  const [projectsRoot, setProjectsRoot] = useState(settings?.projectsRoot || '');
  const [defaultAgentProvider, setDefaultAgentProvider] = useState(
    settings?.defaultAgentProvider || 'claude'
  );
  const [defaultAgentModel, setDefaultAgentModel] = useState(
    settings?.defaultAgentModel || 'opus'
  );
  const [defaultAgentReasoning, setDefaultAgentReasoning] = useState<string>(
    settings?.defaultAgentReasoningEffort || 'medium'
  );
  const [autoApprove, setAutoApprove] = useState(
    settings?.autoApproveCliEdits || false
  );
  const [autoDispatch, setAutoDispatch] = useState(
    settings?.autoDispatch || false
  );
  const [notificationsEnabled, setNotificationsEnabled] = useState(
    settings?.notificationsEnabled ?? true
  );
  const [savedToast, setSavedToast] = useState('');

  useEffect(() => {
    if (settings) {
      setProjectsRoot(settings.projectsRoot);
      setDefaultAgentProvider(settings.defaultAgentProvider);
      setDefaultAgentModel(settings.defaultAgentModel);
      setDefaultAgentReasoning(settings.defaultAgentReasoningEffort || 'medium');
      setAutoApprove(settings.autoApproveCliEdits);
      setAutoDispatch(!!settings.autoDispatch);
      setNotificationsEnabled(settings.notificationsEnabled ?? true);
    }
  }, [settings]);

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!settings) return;
    await saveSettings({
      ...settings,
      projectsRoot,
      defaultAgentProvider,
      defaultAgentModel,
      defaultAgentReasoningEffort: defaultAgentReasoning,
      autoApproveCliEdits: autoApprove,
      autoDispatch,
      notificationsEnabled,
    });
    setSavedToast('Einstellungen gespeichert.');
    setTimeout(() => setSavedToast(''), 2500);
  };

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header
        data-tauri-drag-region
        className="h-12 px-6 border-b border-white/[0.08] flex items-center justify-between shrink-0"
      >
        <h1 className="text-[14px] font-medium text-white">Settings & Speech-to-Text</h1>
        {savedToast && (
          <span className="text-[12px] text-zinc-300 font-mono">{savedToast}</span>
        )}
      </header>

      <div className="flex-1 overflow-y-auto p-6 space-y-6 max-w-3xl">
        <form
          onSubmit={handleSave}
          className="p-5 rounded-xl bg-[#0f0f13] border border-white/[0.08] space-y-4"
        >
          <div className="flex items-center gap-2 text-[13.5px] font-medium text-white">
            <FolderRoot className="w-4 h-4 text-zinc-400" />
            Workspace & Orchestrierung
          </div>

          <div className="space-y-1.5">
            <label className="text-[12px] text-zinc-400">
              Knight Projects Root (Knight selbst bleibt projektlos; Sub-Agents arbeiten in Unterordnern)
            </label>
            <input
              type="text"
              value={projectsRoot}
              onChange={(e) => setProjectsRoot(e.target.value)}
              className="w-full px-3 py-2 rounded-lg bg-[#15151b] border border-white/[0.08] text-[12.5px] font-mono text-white focus:outline-none focus:border-white/25"
            />
          </div>

          <div className="flex items-center justify-between gap-4 p-3 rounded-lg bg-white/[0.02] border border-white/[0.07]">
            <div>
              <div className="text-[12.5px] font-medium text-zinc-200">
                Standard Sub-Agent Modell & Reasoning
              </div>
              <div className="text-[11.5px] text-zinc-500 mt-0.5">
                Wird für neue Sub-Agents und Delegationspläne vorausgewählt.
              </div>
            </div>
            <ModelPicker
              provider={defaultAgentProvider}
              model={defaultAgentModel}
              reasoningEffort={defaultAgentReasoning}
              direction="down"
              onChange={(p, m, eff) => {
                setDefaultAgentProvider(p);
                setDefaultAgentModel(m);
                if (eff) setDefaultAgentReasoning(eff);
              }}
            />
          </div>

          <label className="flex items-start gap-3 p-3 rounded-lg bg-white/[0.02] border border-white/[0.07] cursor-pointer">
            <input
              type="checkbox"
              checked={autoApprove}
              onChange={(e) => setAutoApprove(e.target.checked)}
              className="mt-0.5 accent-white"
            />
            <div>
              <div className="text-[12.5px] font-medium text-zinc-200 flex items-center gap-1.5">
                <Shield className="w-3.5 h-3.5 text-zinc-400" />
                CLI Auto-Approve für Sub-Agents aktivieren
              </div>
              <div className="text-[11.5px] text-zinc-500 mt-0.5">
                Übergibt non-interactive Auto-Flags (`--dangerously-skip-permissions`, `--full-auto`, `--mode auto`) im isolierten Projekt-Unterordner.
              </div>
            </div>
          </label>

          <label className="flex items-start gap-3 p-3 rounded-lg bg-white/[0.02] border border-white/[0.07] cursor-pointer">
            <input
              type="checkbox"
              checked={autoDispatch}
              onChange={(e) => setAutoDispatch(e.target.checked)}
              className="mt-0.5 accent-white"
            />
            <div>
              <div className="text-[12.5px] font-medium text-zinc-200 flex items-center gap-1.5">
                <Zap className="w-3.5 h-3.5 text-zinc-400" />
                Auto-Dispatch (Sub-Agents direkt ohne Bestätigung starten)
              </div>
              <div className="text-[11.5px] text-zinc-500 mt-0.5">
                Wenn aktiv, startet Knight vorgeschlagene Delegationspläne und Stage-Pipelines sofort automatisch.
              </div>
            </div>
          </label>

          <label className="flex items-start gap-3 p-3 rounded-lg bg-white/[0.02] border border-white/[0.07] cursor-pointer">
            <input
              type="checkbox"
              checked={notificationsEnabled}
              onChange={(e) => setNotificationsEnabled(e.target.checked)}
              className="mt-0.5 accent-white"
            />
            <div>
              <div className="text-[12.5px] font-medium text-zinc-200 flex items-center gap-1.5">
                <Bell className="w-3.5 h-3.5 text-zinc-400" />
                Native Desktop-Benachrichtigungen & Sound
              </div>
              <div className="text-[11.5px] text-zinc-500 mt-0.5">
                Informiert dich per System-Notification, sobald ein Sub-Agent im Hintergrund fertig ist.
              </div>
            </div>
          </label>

          <div className="flex justify-end">
            <button
              type="submit"
              className="flex items-center gap-1.5 px-3.5 py-2 rounded-lg bg-white text-black text-[12.5px] font-medium hover:bg-zinc-200 transition"
            >
              <Check className="w-3.5 h-3.5" />
              Speichern
            </button>
          </div>
        </form>

        {/* Speech-to-Text Prepared Layer */}
        <section className="p-5 rounded-xl bg-[#0f0f13] border border-white/[0.08] space-y-4">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-[13.5px] font-medium text-white">
              <Mic className="w-4 h-4 text-zinc-400" />
              Speech-to-Text
            </div>
            <span
              className={`px-2 py-0.5 rounded-full text-[11px] font-mono border ${
                sttStatus?.ready
                  ? 'border-white/25 bg-white/10 text-white'
                  : 'border-white/10 bg-white/[0.04] text-zinc-300'
              }`}
            >
              {sttStatus?.ready ? 'groq · aktiv' : sttStatus?.activeProvider || 'stub'}
            </span>
          </div>

          <p className="text-[12px] text-zinc-400 leading-relaxed">
            {sttStatus?.message}
          </p>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-2.5">
            {(sttStatus?.availableProviders || []).map((p) => {
              const selected = sttStatus?.activeProvider === p.id;
              return (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => selectSttProvider(p.id)}
                  className={`text-left p-3 rounded-xl border transition ${
                    selected
                      ? 'bg-white/[0.08] border-white/25'
                      : 'bg-[#141419] border-white/[0.07] hover:border-white/15'
                  }`}
                >
                  <div className="flex items-center justify-between">
                    <span className="text-[12.5px] font-medium text-white">{p.name}</span>
                    <span className="text-[10.5px] font-mono text-zinc-400">
                      {p.status}
                    </span>
                  </div>
                  <div className="text-[11.5px] text-zinc-500 mt-1">{p.description}</div>
                </button>
              );
            })}
          </div>
        </section>
      </div>
    </div>
  );
}
