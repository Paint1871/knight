import { useState } from 'react';
import { Check, KeyRound, Plus, RefreshCw, Terminal, Zap } from 'lucide-react';
import { testApiProvider } from '../lib/tauri';
import { useKnightStore } from '../store/knightStore';
import type { ApiProviderConfig } from '../types/knight';

export function ProvidersView() {
  const { discoveredClis, apiProviders, refreshClis, saveProvider } = useKnightStore();
  const [editing, setEditing] = useState<Record<string, ApiProviderConfig>>({});
  const [testResults, setTestResults] = useState<Record<string, string>>({});
  const [newModelInput, setNewModelInput] = useState<Record<string, string>>({});

  const getDraft = (p: ApiProviderConfig) => editing[p.id] || p;

  const updateDraft = (p: ApiProviderConfig, patch: Partial<ApiProviderConfig>) => {
    setEditing((prev) => ({
      ...prev,
      [p.id]: { ...getDraft(p), ...patch },
    }));
  };

  const handleSave = async (p: ApiProviderConfig) => {
    const draft = getDraft(p);
    await saveProvider(draft);
    setTestResults((prev) => ({ ...prev, [p.id]: 'Gespeichert.' }));
  };

  const handleTest = async (p: ApiProviderConfig) => {
    const draft = getDraft(p);
    setTestResults((prev) => ({ ...prev, [p.id]: 'Teste Verbindung...' }));
    try {
      const res = await testApiProvider(draft);
      setTestResults((prev) => ({ ...prev, [p.id]: res }));
    } catch (err) {
      setTestResults((prev) => ({ ...prev, [p.id]: `Fehler: ${String(err)}` }));
    }
  };

  const handleAddModel = (p: ApiProviderConfig) => {
    const modelName = (newModelInput[p.id] || '').trim();
    if (!modelName) return;
    const draft = getDraft(p);
    if (!draft.models.includes(modelName)) {
      updateDraft(p, { models: [...draft.models, modelName] });
    }
    setNewModelInput((prev) => ({ ...prev, [p.id]: '' }));
  };

  return (
    <div className="h-full flex flex-col overflow-hidden">
      <header
        data-tauri-drag-region
        className="h-12 px-6 border-b border-white/[0.08] flex items-center justify-between shrink-0"
      >
        <h1 className="text-[14px] font-medium text-white">CLIs & API Providers</h1>
        <button
          onClick={() => refreshClis()}
          className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-[12px] text-zinc-200 transition"
        >
          <RefreshCw className="w-3.5 h-3.5" />
          CLIs neu scannen
        </button>
      </header>

      <div className="flex-1 overflow-y-auto p-6 space-y-8">
        {/* Local CLIs */}
        <section className="space-y-3">
          <div>
            <h2 className="text-[13px] font-medium text-white">Lokale AI-CLIs</h2>
            <p className="text-[12px] text-zinc-500">
              Automatisch im System-PATH erkannt — nutzbar für Sub-Agents und Knight.
            </p>
          </div>

          <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-3">
            {discoveredClis.map((cli) => (
              <div
                key={cli.id}
                className="p-4 rounded-xl bg-[#0f0f13] border border-white/[0.08] space-y-2"
              >
                <div className="flex items-center justify-between">
                  <div className="flex items-center gap-2">
                    <Terminal className="w-4 h-4 text-zinc-400" />
                    <span className="text-[13px] font-medium text-white">{cli.name}</span>
                  </div>
                  <span
                    className={`px-2 py-0.5 rounded-full text-[11px] font-mono border ${
                      cli.available
                        ? 'bg-white/10 text-white border-white/20'
                        : 'bg-white/[0.02] text-zinc-500 border-white/[0.06]'
                    }`}
                  >
                    {cli.available ? 'installiert' : 'nicht gefunden'}
                  </span>
                </div>

                <div className="text-[11px] font-mono text-zinc-500 truncate">
                  {cli.binaryPath || `Binary '${cli.id}' nicht im PATH`}
                </div>
                {cli.version && (
                  <div className="text-[11px] font-mono text-zinc-400 truncate">
                    {cli.version}
                  </div>
                )}
                {cli.available && cli.models && cli.models.length > 0 && (
                  <div className="flex flex-wrap gap-1 pt-1">
                    {cli.models.slice(0, 6).map((m) => (
                      <span
                        key={m.id}
                        className="px-1.5 py-0.5 rounded bg-white/[0.04] border border-white/[0.07] text-[10.5px] font-mono text-zinc-300"
                      >
                        {m.label}
                      </span>
                    ))}
                    {cli.models.length > 6 && (
                      <span className="px-1.5 py-0.5 text-[10.5px] font-mono text-zinc-500">
                        +{cli.models.length - 6}
                      </span>
                    )}
                  </div>
                )}
              </div>
            ))}
          </div>
        </section>

        {/* API Providers */}
        <section className="space-y-3">
          <div>
            <h2 className="text-[13px] font-medium text-white">API-Anbieter & Keys</h2>
            <p className="text-[12px] text-zinc-500">
              StepFun (Step 5 / Step 3), OpenAI, Anthropic, Google Gemini & OpenRouter. Lokal unter{' '}
              <code className="text-zinc-400">_knight/config.json</code> gespeichert.
            </p>
          </div>

          <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
            {apiProviders.map((provider) => {
              const draft = getDraft(provider);
              return (
                <div
                  key={provider.id}
                  className="p-4 rounded-xl bg-[#0f0f13] border border-white/[0.08] space-y-3"
                >
                  <div className="flex items-center justify-between">
                    <div className="flex items-center gap-2">
                      <KeyRound className="w-4 h-4 text-zinc-400" />
                      <span className="text-[13.5px] font-medium text-white">
                        {draft.name}
                      </span>
                      <span className="text-[11px] font-mono text-zinc-500">
                        ({draft.id})
                      </span>
                    </div>
                    <span
                      className={`text-[11px] font-mono ${
                        draft.apiKey ? 'text-zinc-200' : 'text-zinc-500'
                      }`}
                    >
                      {draft.apiKey ? 'Key hinterlegt' : 'Kein Key'}
                    </span>
                  </div>

                  <div className="space-y-2">
                    <input
                      type="text"
                      value={draft.baseUrl}
                      onChange={(e) => updateDraft(provider, { baseUrl: e.target.value })}
                      placeholder="Base URL"
                      className="w-full px-3 py-1.5 rounded-lg bg-[#15151b] border border-white/[0.08] text-[12px] font-mono text-zinc-300 focus:outline-none focus:border-white/25"
                    />
                    <input
                      type="password"
                      value={draft.apiKey}
                      onChange={(e) => updateDraft(provider, { apiKey: e.target.value })}
                      placeholder={`${draft.name} API Key einfügen...`}
                      className="w-full px-3 py-1.5 rounded-lg bg-[#15151b] border border-white/[0.08] text-[12px] font-mono text-white focus:outline-none focus:border-white/25"
                    />
                  </div>

                  {/* Models chips + add custom */}
                  <div className="space-y-2">
                    <div className="flex flex-wrap gap-1.5">
                      {draft.models.map((m) => (
                        <span
                          key={m}
                          className="px-2 py-0.5 rounded-md bg-white/[0.05] border border-white/[0.08] text-[11px] font-mono text-zinc-300"
                        >
                          {m}
                        </span>
                      ))}
                    </div>
                    <div className="flex gap-2">
                      <input
                        type="text"
                        value={newModelInput[provider.id] || ''}
                        onChange={(e) =>
                          setNewModelInput((prev) => ({
                            ...prev,
                            [provider.id]: e.target.value,
                          }))
                        }
                        placeholder="Modell hinzufügen (z.B. step-5-pro)"
                        className="flex-1 px-2.5 py-1 rounded-lg bg-[#15151b] border border-white/[0.08] text-[11.5px] font-mono text-zinc-300 focus:outline-none"
                      />
                      <button
                        type="button"
                        onClick={() => handleAddModel(provider)}
                        className="px-2.5 py-1 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] border border-white/[0.08] text-[11.5px] text-zinc-200 flex items-center gap-1"
                      >
                        <Plus className="w-3 h-3" />
                        Modell
                      </button>
                    </div>
                  </div>

                  <div className="flex items-center justify-between pt-1">
                    <div className="text-[11.5px] text-zinc-400 truncate pr-2">
                      {testResults[provider.id] || ''}
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        onClick={() => handleTest(provider)}
                        className="flex items-center gap-1 px-2.5 py-1.5 rounded-lg bg-white/[0.06] hover:bg-white/[0.11] border border-white/[0.08] text-[12px] text-zinc-200 transition"
                      >
                        <Zap className="w-3 h-3" />
                        Test
                      </button>
                      <button
                        onClick={() => handleSave(provider)}
                        className="flex items-center gap-1 px-3 py-1.5 rounded-lg bg-white text-black text-[12px] font-medium hover:bg-zinc-200 transition"
                      >
                        <Check className="w-3 h-3" />
                        Speichern
                      </button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      </div>
    </div>
  );
}
