use std::fs;
use std::path::Path;

use crate::state::UsageSnapshot;

/// Returns approximate cost in USD for a model based on per-1M-token rates.
/// Cached tokens are billed at 10% of the model's uncached input rate.
pub fn estimate_cost_usd(
    model: &str,
    input_tokens: u64,
    cached_tokens: u64,
    output_tokens: u64,
) -> f64 {
    let m = model.to_lowercase();
    let (in_per_m, out_per_m) = if m.contains("opus") {
        (15.0, 75.0)
    } else if m.contains("sonnet") {
        (3.0, 15.0)
    } else if m.contains("haiku") {
        (0.8, 4.0)
    } else if m.contains("gpt-6") || m.contains("gpt-5") || m.contains("o3") {
        (2.0, 8.0)
    } else if m.contains("gpt-4.1") || m.contains("gpt-4o") {
        (2.5, 10.0)
    } else if m.contains("o4-mini") || m.contains("mini") {
        (0.5, 2.0)
    } else if m.contains("gemini-4-neon") || m.contains("gemini-2.5-pro") {
        (1.25, 10.0)
    } else if m.contains("gemini-4") || m.contains("gemini") {
        (0.15, 0.60)
    } else if m.contains("step-5") || m.contains("step-3") {
        (0.8, 2.4)
    } else if m.contains("step") {
        (0.3, 0.9)
    } else if m.contains("llama") || m.contains("qwen") || m.contains("deepseek") {
        (0.0, 0.0)
    } else {
        (1.5, 6.0)
    };

    let in_cost = (input_tokens as f64 / 1_000_000.0) * in_per_m;
    let cached_cost = (cached_tokens as f64 / 1_000_000.0) * (in_per_m * 0.1);
    let out_cost = (output_tokens as f64 / 1_000_000.0) * out_per_m;
    ((in_cost + cached_cost + out_cost) * 100_000.0).round() / 100_000.0
}

pub fn write_usage_json(projects_root: &Path, snapshot: &UsageSnapshot) -> Result<(), String> {
    let knight_dir = projects_root.join("_knight");
    fs::create_dir_all(&knight_dir).map_err(|e| format!("Failed creating _knight dir: {e}"))?;
    let path = knight_dir.join("usage.json");
    let json = serde_json::to_string_pretty(snapshot)
        .map_err(|e| format!("Failed serializing usage snapshot: {e}"))?;
    fs::write(&path, json).map_err(|e| format!("Failed writing usage.json: {e}"))?;
    Ok(())
}

pub fn write_live_usage_dashboard(
    projects_root: &Path,
    snapshot: &UsageSnapshot,
) -> Result<String, String> {
    write_usage_json(projects_root, snapshot)?;
    let knight_dir = projects_root.join("_knight");
    let html_path = knight_dir.join("usage.html");

    let html = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>Knight — Live Usage & Cost Counter</title>
  <style>
    :root {
      color-scheme: dark;
      --bg: #09090b;
      --panel: #101014;
      --border: rgba(255,255,255,0.08);
      --text: #fafafa;
      --muted: #a1a1aa;
    }
    * { box-sizing: border-box; }
    body {
      margin: 0;
      padding: 28px;
      background: radial-gradient(circle at 50% -10%, rgba(255,255,255,0.06), transparent 55%), var(--bg);
      color: var(--text);
      font-family: -apple-system, BlinkMacSystemFont, "Inter", "Segoe UI", sans-serif;
    }
    .header {
      display: flex;
      justify-content: space-between;
      align-items: center;
      margin-bottom: 24px;
      padding-bottom: 16px;
      border-bottom: 1px solid var(--border);
    }
    .brand { display: flex; align-items: center; gap: 12px; }
    .orb {
      width: 12px; height: 12px; border-radius: 999px;
      background: #ffffff;
      box-shadow: 0 0 14px rgba(255,255,255,0.75);
    }
    .title { font-size: 15px; font-weight: 600; letter-spacing: 0.02em; }
    .sub { font-size: 12px; color: var(--muted); }
    .grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(180px, 1fr));
      gap: 12px;
      margin-bottom: 22px;
    }
    .card {
      background: var(--panel);
      border: 1px solid var(--border);
      border-radius: 10px;
      padding: 16px;
    }
    .label { font-size: 11px; text-transform: uppercase; letter-spacing: 0.08em; color: var(--muted); }
    .value { font-size: 26px; font-weight: 600; margin-top: 8px; font-variant-numeric: tabular-nums; }
    .table-wrap {
      background: var(--panel);
      border: 1px solid var(--border);
      border-radius: 10px;
      overflow-x: auto;
    }
    table { width: 100%; border-collapse: collapse; font-size: 13px; }
    th, td { padding: 11px 14px; text-align: left; border-bottom: 1px solid var(--border); }
    th { font-size: 11px; text-transform: uppercase; letter-spacing: 0.07em; color: var(--muted); font-weight: 500; }
    tr:last-child td { border-bottom: none; }
    .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-variant-numeric: tabular-nums; }
    .pill {
      display: inline-block; padding: 2px 8px; border-radius: 999px;
      border: 1px solid var(--border); font-size: 11px; color: #e4e4e7;
    }
  </style>
</head>
<body>
  <div class="header">
    <div class="brand">
      <div class="orb"></div>
      <div>
        <div class="title">KNIGHT // LIVE USAGE COUNTER</div>
        <div class="sub" id="updated-at">Syncing every 1s...</div>
      </div>
    </div>
    <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap;">
      <select id="cat-filter" style="background:#101014;color:#fafafa;border:1px solid var(--border);border-radius:8px;padding:4px 8px;font-size:12px;">
        <option value="all">All</option>
        <option value="agent">Sub-Agents only</option>
        <option value="knight">Knight only</option>
      </select>
      <select id="proj-filter" style="background:#101014;color:#fafafa;border:1px solid var(--border);border-radius:8px;padding:4px 8px;font-size:12px;">
        <option value="all">All projects</option>
      </select>
      <div class="pill" id="active-pill">0 active</div>
    </div>
  </div>

  <div class="grid">
    <div class="card">
      <div class="label">Total Tokens</div>
      <div class="value mono" id="total-tokens">0</div>
    </div>
    <div class="card">
      <div class="label">Estimated API Cost</div>
      <div class="value mono" id="total-cost">$0.0000</div>
    </div>
    <div class="card">
      <div class="label">Cumulative Duration</div>
      <div class="value mono" id="total-duration">0.0s</div>
    </div>
    <div class="card">
      <div class="label">Speed</div>
      <div class="value mono" id="avg-tps">0.0 tok/s</div>
    </div>
    <div class="card">
      <div class="label">In / Out Split</div>
      <div class="value mono" id="token-split" style="font-size: 18px; margin-top: 12px;">0 / 0</div>
    </div>
  </div>

  <div class="table-wrap">
    <table>
      <thead>
        <tr>
          <th>Task / Label</th>
          <th>Provider</th>
          <th>Model</th>
          <th>Tokens (In / Out)</th>
          <th>Speed</th>
          <th>Duration</th>
          <th>Est. API Cost</th>
          <th>Status</th>
        </tr>
      </thead>
      <tbody id="rows">
        <tr><td colspan="8" style="color: #71717a;">No usage recorded yet.</td></tr>
      </tbody>
    </table>
  </div>

  <script>
    const fmtInt = (n) => Number(n || 0).toLocaleString('en-US');
    const fmtCompact = (n) => {
      const v = Number(n || 0);
      if (v >= 1_000_000) return (v / 1_000_000).toFixed(1) + 'M';
      if (v >= 1_000) return (v / 1_000).toFixed(1) + 'k';
      return String(v);
    };
    const fmtMs = (ms) => {
      const totalSec = Math.max(0, Number(ms || 0) / 1000);
      if (totalSec < 60) return totalSec.toFixed(1) + 's';
      const whole = Math.floor(totalSec);
      const h = Math.floor(whole / 3600);
      const m = Math.floor((whole % 3600) / 60);
      const s = whole % 60;
      if (h > 0) return `${h}h ${String(m).padStart(2, '0')}m ${String(s).padStart(2, '0')}s`;
      return `${m}m ${String(s).padStart(2, '0')}s`;
    };
    const fmtUsd = (v) => '$' + Number(v || 0).toFixed(4);
    const fmtTps = (v) => Number(v || 0) > 0 ? Number(v).toFixed(1) + ' tok/s' : '—';
    let lastData = null;

    function render() {
      if (!lastData) return;
      const cat = document.getElementById('cat-filter').value;
      const proj = document.getElementById('proj-filter').value;

      const allEntries = (lastData.entries || []).slice();
      const filtered = allEntries.filter(e => {
        const eCat = e.category || (String(e.label || '').startsWith('Knight:') ? 'knight' : 'agent');
        if (cat !== 'all' && eCat !== cat) return false;
        if (proj !== 'all' && (e.projectSlug || '') !== proj) return false;
        return true;
      });

      const totIn = filtered.reduce((s, e) => s + (e.inputTokens || 0), 0);
      const totCached = filtered.reduce((s, e) => s + (e.cachedTokens || 0), 0);
      const totOut = filtered.reduce((s, e) => s + (e.outputTokens || 0), 0);
      const totMs = filtered.reduce((s, e) => s + (e.durationMs || 0), 0);
      const totCost = filtered.reduce((s, e) => s + (e.estimatedCostUsd || 0), 0);
      const speedEntries = filtered.filter(e => (e.outputTokens || 0) > 0 && (e.durationMs || 0) > 0);
      const spOut = speedEntries.reduce((s, e) => s + e.outputTokens, 0);
      const spMs = speedEntries.reduce((s, e) => s + e.durationMs, 0);
      const avgTps = spMs > 0 ? (spOut / (spMs / 1000)) : 0;

      document.getElementById('total-tokens').textContent = fmtInt(totIn + totOut);
      document.getElementById('total-cost').textContent = fmtUsd(totCost);
      document.getElementById('total-duration').textContent = fmtMs(totMs);
      document.getElementById('avg-tps').textContent = fmtTps(avgTps);
      document.getElementById('token-split').textContent =
        fmtInt(totIn) + ' / ' + fmtInt(totOut) + (totCached > 0 ? ' · ' + fmtCompact(totCached) + ' cached' : '');

      const tbody = document.getElementById('rows');
      const entries = filtered.slice().reverse();
      if (entries.length === 0) {
        tbody.innerHTML = '<tr><td colspan="8" style="color:#71717a;">No matching usage entries.</td></tr>';
        return;
      }
      tbody.innerHTML = entries.map(e => `
        <tr>
          <td>${escapeHtml(e.label)}</td>
          <td class="mono">${escapeHtml(e.provider)}</td>
          <td class="mono">${escapeHtml(e.model)}</td>
          <td class="mono">${fmtInt(e.inputTokens)} / ${fmtInt(e.outputTokens)}${(e.cachedTokens || 0) > 0 ? ` <span style="color:#71717a;font-size:11px;">(+${fmtCompact(e.cachedTokens)} cached)</span>` : ''}</td>
          <td class="mono">${fmtTps(e.tokensPerSecond)}</td>
          <td class="mono">${fmtMs(e.durationMs)}</td>
          <td class="mono">${fmtUsd(e.estimatedCostUsd)}</td>
          <td><span class="pill">${escapeHtml(e.status)}</span></td>
        </tr>
      `).join('');
    }

    async function refresh() {
      try {
        const res = await fetch('/_knight/usage.json?t=' + Date.now(), { cache: 'no-store' });
        if (!res.ok) return;
        const data = await res.json();
        lastData = data;
        document.getElementById('updated-at').textContent = 'Last update: ' + new Date(data.updatedAt).toLocaleTimeString();
        document.getElementById('active-pill').textContent = (data.activeCount || 0) + ' active';

        const projSel = document.getElementById('proj-filter');
        const currentProj = projSel.value;
        const slugs = Array.from(new Set((data.entries || []).map(e => e.projectSlug).filter(Boolean))).sort();
        projSel.innerHTML = '<option value="all">All projects</option>' + slugs.map(s => `<option value="${escapeHtml(s)}">${escapeHtml(s)}</option>`).join('');
        if (slugs.includes(currentProj)) projSel.value = currentProj;

        render();
      } catch (_) {}
    }

    document.getElementById('cat-filter').addEventListener('change', render);
    document.getElementById('proj-filter').addEventListener('change', render);

    function escapeHtml(str) {
      return String(str || '').replace(/[&<>"']/g, s => ({
        '&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'
      }[s]));
    }

    refresh();
    setInterval(refresh, 1000);
  </script>
</body>
</html>"#;

    fs::write(&html_path, html).map_err(|e| format!("Failed writing usage.html: {e}"))?;
    Ok(html_path.to_string_lossy().to_string())
}
