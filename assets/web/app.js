(() => {
  'use strict';

  const TOKEN = new URLSearchParams(location.search).get('token') || '';
  const $ = (id) => document.getElementById(id);
  const clone = (o) => JSON.parse(JSON.stringify(o));
  const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
  const str = (v, fb) => (typeof v === 'string' ? v : (v == null ? (fb ?? '') : String(v)));
  const num = (v, fb) => { const n = Number(v); return Number.isFinite(n) ? n : fb; };
  const clamp = (n, lo, hi) => Math.min(hi, Math.max(lo, n));
  const pad2 = (n) => String(n).padStart(2, '0');
  const fmtMs = (v) => { const n = Number(v); return Number.isFinite(n) && n >= 0 ? Math.round(n) + ' ms' : '—'; };

  const DEFAULT_CFG = {
    version: 1,
    enabled: true,
    model: {
      base_url: 'https://opencode.ai/inference/openai/v1',
      api_key: 'public',
      model: 'deepseek-v4.1-flash-free',
      fallback: ['big-pickle', 'flint-v1.1-free'],
      effort: 'low',
      timeout_secs: 45
    },
    triggers: {
      chinese: true,
      english_min_words: 3,
      ignore_prefixes: ['#', '!', '\\', 'sudo ', 'export ', 'local ', 'typeset ', 'alias ', 'unalias ', 'cd ', 'source ', '. ', 'eval ', 'exec ']
    },
    prompt: { agent_system: '', cmd_system: '', fix_system: '' },
    ui: { web_port: 0, open_browser: true, theme: 'paper' }
  };

  const state = {
    config: null,
    meta: null,
    models: [],
    modelsError: null,
    modelsSource: '',
    logs: null,
    logsError: null,
    dirty: false,
    activeTab: 'overview',
    pgMode: 'cmd',
    pgResult: null,
    pgError: null,
    triggerSeq: 0,
    triggerTimer: null
  };

  /* ---------- API ---------- */
  async function api(path, opts = {}) {
    const headers = Object.assign({ 'X-OCNL-Token': TOKEN }, opts.body !== undefined ? { 'Content-Type': 'application/json' } : {}, opts.headers || {});
    let res;
    try {
      res = await fetch(path, {
        method: opts.method || (opts.body !== undefined ? 'POST' : 'GET'),
        headers,
        body: opts.body !== undefined ? JSON.stringify(opts.body) : undefined
      });
    } catch (e) {
      const err = new Error('无法连接本地服务：' + (e && e.message ? e.message : e));
      err.network = true;
      throw err;
    }
    let data = null;
    try { data = await res.json(); } catch (_) { data = null; }
    if (!res.ok || (data && data.ok === false)) {
      const msg = (data && (data.error || data.message || data.reason)) || ('HTTP ' + res.status);
      const err = new Error(String(msg));
      err.status = res.status;
      err.data = data;
      throw err;
    }
    return data || {};
  }

  function normalizeConfig(raw, defaults) {
    raw = raw && typeof raw === 'object' ? raw : {};
    const d = clone(DEFAULT_CFG);
    if (defaults && typeof defaults === 'object') {
      const dd = clone(defaults);
      d.model = Object.assign(d.model, dd.model || {});
      d.triggers = Object.assign(d.triggers, dd.triggers || {});
      d.prompt = Object.assign(d.prompt, dd.prompt || {});
      d.ui = Object.assign(d.ui, dd.ui || {});
      if (dd.version != null) d.version = dd.version;
    }
    const rm = raw.model && typeof raw.model === 'object' ? raw.model : {};
    const rt = raw.triggers && typeof raw.triggers === 'object' ? raw.triggers : {};
    const rp = raw.prompt && typeof raw.prompt === 'object' ? raw.prompt : {};
    const ru = raw.ui && typeof raw.ui === 'object' ? raw.ui : {};
    const m = Object.assign({}, d.model, rm);
    const t = Object.assign({}, d.triggers, rt);
    const p = Object.assign({}, d.prompt, rp);
    const u = Object.assign({}, d.ui, ru);
    const fallback = Array.isArray(rm.fallback) ? rm.fallback.filter((x) => typeof x === 'string' && x) : (Array.isArray(d.model.fallback) ? d.model.fallback.slice() : []);
    const prefixes = Array.isArray(rt.ignore_prefixes) ? rt.ignore_prefixes.filter((x) => typeof x === 'string') : (Array.isArray(d.triggers.ignore_prefixes) ? d.triggers.ignore_prefixes.slice() : []);
    return {
      version: num(raw.version, num(d.version, 1)),
      enabled: raw.enabled !== undefined ? !!raw.enabled : d.enabled !== false,
      model: {
        base_url: str(m.base_url, DEFAULT_CFG.model.base_url),
        api_key: str(m.api_key, DEFAULT_CFG.model.api_key),
        model: str(m.model, d.model.model || DEFAULT_CFG.model.model),
        fallback: fallback.filter((x, i) => fallback.indexOf(x) === i),
        effort: str(m.effort, d.model.effort || 'low'),
        timeout_secs: clamp(num(m.timeout_secs, num(d.model.timeout_secs, 45)), 1, 600)
      },
      triggers: {
        chinese: t.chinese !== undefined ? !!t.chinese : true,
        english_min_words: clamp(Math.round(num(t.english_min_words, num(d.triggers.english_min_words, 3))), 1, 8),
        ignore_prefixes: prefixes
      },
      prompt: {
        agent_system: str(p.agent_system, d.prompt.agent_system ?? ''),
        cmd_system: str(p.cmd_system, d.prompt.cmd_system ?? ''),
        fix_system: str(p.fix_system, d.prompt.fix_system ?? '')
      },
      ui: {
        web_port: num(u.web_port, num(d.ui.web_port, 0)),
        open_browser: u.open_browser !== false,
        theme: str(u.theme, d.ui.theme || 'paper')
      }
    };
  }

  function defaults() {
    const d = state.meta && state.meta.defaults && typeof state.meta.defaults === 'object' ? state.meta.defaults : null;
    return normalizeConfig({}, d);
  }

  /* ---------- Toast + banner ---------- */
  let toastTimer = null;
  function toast(msg, kind = 'ok') {
    const el = $('toast');
    el.textContent = msg;
    el.className = 'toast ' + (kind === 'error' ? 'error' : kind === 'ok' ? 'ok' : '');
    el.classList.remove('hidden');
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => el.classList.add('hidden'), kind === 'error' ? 4200 : 2600);
  }
  function showBanner(msg, detail) {
    const el = $('globalBanner');
    el.innerHTML = '<span>' + esc(msg) + (detail ? ' <small>' + esc(detail) + '</small>' : '') + '</span>';
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'ink-btn ink-btn-paper compact';
    btn.textContent = '重新加载';
    btn.addEventListener('click', () => { btn.disabled = true; loadAll(); });
    el.appendChild(btn);
    el.classList.remove('hidden');
  }
  function hideBanner() { $('globalBanner').classList.add('hidden'); }

  function markDirty() {
    if (state.dirty) return;
    state.dirty = true;
    renderTopbar();
  }

  /* ---------- Tabs ---------- */
  function switchTab(tab) {
    state.activeTab = tab;
    document.querySelectorAll('.nav-tab').forEach((b) => b.classList.toggle('active', b.dataset.tab === tab));
    document.querySelectorAll('.tab-panel').forEach((p) => p.classList.toggle('active', p.dataset.panel === tab));
    window.scrollTo({ top: 0, behavior: 'auto' });
  }
  function initTabs() {
    document.querySelectorAll('.nav-tab').forEach((b) => b.addEventListener('click', () => switchTab(b.dataset.tab)));
  }

  /* ---------- Load ---------- */
  async function loadAll() {
    const [cfgRes, modelsRes, logsRes] = await Promise.allSettled([
      api('/api/config'),
      api('/api/models'),
      api('/api/logs')
    ]);

    if (cfgRes.status === 'fulfilled') {
      const d = cfgRes.value || {};
      state.meta = d.meta && typeof d.meta === 'object' ? d.meta : {};
      state.config = normalizeConfig(d.config, state.meta.defaults);
      state.dirty = false;
      hideBanner();
      if (!TOKEN) showBanner('提示：URL 中缺少 ?token= 参数。', '若服务端启用了令牌校验，请从 `oc-nl web` 打开的链接进入。');
    } else {
      const err = cfgRes.reason || new Error('未知错误');
      state.config = state.config || normalizeConfig({}, null);
      state.meta = state.meta || {};
      showBanner('加载配置失败：' + err.message, '请确认本地服务正在运行，且 URL 中的 ?token= 正确。');
    }

    if (modelsRes.status === 'fulfilled') {
      const d = modelsRes.value || {};
      state.models = Array.isArray(d.models) ? d.models.filter((m) => m && typeof m === 'object' && m.id) : [];
      state.modelsSource = str(d.source, 'builtin');
      state.modelsError = null;
    } else {
      state.models = [];
      state.modelsSource = '';
      state.modelsError = (modelsRes.reason && modelsRes.reason.message) || '加载失败';
    }

    if (logsRes.status === 'fulfilled') {
      const d = logsRes.value || {};
      state.logs = { entries: Array.isArray(d.entries) ? d.entries : [], stats: d.stats && typeof d.stats === 'object' ? d.stats : { total: 0, ok: 0, fail: 0, avg_latency_ms: 0, by_model: [] } };
      state.logsError = null;
    } else {
      state.logs = null;
      state.logsError = (logsRes.reason && logsRes.reason.message) || '加载失败';
    }

    renderAll();
  }

  function modelLabel(id) {
    const found = state.models.find((m) => m && m.id === id);
    return found && found.name ? found.name : id || '—';
  }

  /* ---------- Topbar ---------- */
  function renderTopbar() {
    const pill = $('statusPill');
    pill.textContent = state.dirty ? '未保存' : '已保存';
    pill.classList.toggle('dirty', state.dirty);
    pill.classList.toggle('saved', !state.dirty);
    const modelId = state.config ? state.config.model.model : '';
    $('modelPill').textContent = '模型：' + (modelId || '—');
    $('modelPill').title = modelLabel(modelId) + (modelId ? ' · ' + modelId : '');
  }

  /* ---------- Overview ---------- */
  function renderOverview() {
    const cfg = state.config;
    const meta = state.meta || {};
    $('metaVersion').textContent = meta.version != null ? 'v' + meta.version : '—';
    $('metaConfigPath').textContent = meta.config_path || '—';
    $('metaConfigPath').title = meta.config_path || '';
    $('metaBinary').textContent = meta.binary || '—';
    $('metaBinary').title = meta.binary || '';
    $('metaZshrc').textContent = meta.zshrc_enabled === undefined ? '—' : (meta.zshrc_enabled ? '已启用' : '未启用');

    const stats = (state.logs && state.logs.stats) || {};
    const total = num(stats.total, 0), ok = num(stats.ok, 0), fail = num(stats.fail, 0);
    $('statTotal').textContent = String(total);
    const rate = total > 0 ? Math.round((ok / total) * 100) + '%' : '—';
    $('statSuccess').textContent = rate;
    $('statLatency').textContent = total > 0 && stats.avg_latency_ms != null ? fmtMs(stats.avg_latency_ms) : '—';
    $('statModel').textContent = cfg.model.model || '—';
    $('statModel').title = cfg.model.model || '';

    const sw = $('enabledSwitch');
    sw.checked = !!cfg.enabled;
    const t = clamp(Math.round(num(cfg.model.timeout_secs, 45)), 1, 600);
    $('timeoutVal').textContent = String(t);
    $('timeoutRange').value = String(clamp(t, 10, 120));

    const bubble = $('heroBubbleText');
    if (state.dirty) bubble.textContent = '“有还没落墨的修改～记得按右上角的「保存配置」，不然刷新就没了哦。”';
    else if (!cfg.enabled) bubble.textContent = '“代理开关现在是关着的。终端里的自然语言会直接交给 shell，我可不管啦。”';
    else bubble.textContent = '“嘿！我是墨丸。配置只存在本机，Token 也只走本地接口，放心涂改。”';
  }

  function renderStatChipsFromModels() {
    const pill = $('modelSourcePill');
    if (state.modelsError) { pill.textContent = '来源：加载失败'; return; }
    pill.textContent = '来源：' + (state.modelsSource || '—') + ' · ' + state.models.length + ' 个';
    $('aboutModelSource').textContent = (state.modelsSource || '—') + '（' + state.models.length + ' 个模型）';
  }

  function initOverview() {
    $('enabledSwitch').addEventListener('change', (e) => {
      state.config.enabled = e.target.checked;
      markDirty();
      renderOverview();
    });
    $('timeoutRange').addEventListener('input', (e) => {
      const v = clamp(Math.round(Number(e.target.value) || 45), 10, 120);
      state.config.model.timeout_secs = v;
      $('timeoutVal').textContent = String(v);
      $('timeoutInput').value = String(v);
      markDirty();
    });
    $('pingModelBtn').addEventListener('click', () => pingModel($('pingModelBtn'), $('pingModelResult')));
  }

  async function pingModel(btn, chip) {
    const model = state.config.model.model;
    if (!model) { toast('还没有选择主模型', 'error'); return; }
    btn.disabled = true;
    chip.className = 'result-chip busy';
    chip.textContent = '测试中…';
    try {
      const res = await api('/api/ping', { body: { model } });
      const ok = res.ok !== false;
      chip.className = 'result-chip ' + (ok ? 'ok' : 'fail');
      chip.textContent = ok ? ('✓ 连通 · ' + fmtMs(res.latency_ms)) : ('✗ 失败 · ' + (res.error || '未知错误'));
      chip.title = model;
      toast(ok ? ('模型 ' + model + ' 连通正常') : ('模型 ' + model + ' 连通失败'), ok ? 'ok' : 'error');
    } catch (err) {
      chip.className = 'result-chip fail';
      chip.textContent = '✗ 失败 · ' + err.message;
      chip.title = model;
      toast('连通测试失败：' + err.message, 'error');
    } finally {
      btn.disabled = false;
    }
  }

  /* ---------- Models panel ---------- */
  function renderModelGrid() {
    const grid = $('modelGrid');
    const cur = state.config.model.model;
    if (state.modelsError) {
      grid.innerHTML = '<div class="empty-note">加载模型列表失败：' + esc(state.modelsError) + '（仍可直接在下方填写模型 ID 与回退链）</div>';
      return;
    }
    const list = state.models.slice();
    if (cur && !list.some((m) => m.id === cur)) {
      list.unshift({ id: cur, name: cur, free: false, synthetic: true, note: '当前配置中的模型（不在在线列表中）' });
    }
    if (!list.length) {
      grid.innerHTML = '<div class="empty-note">没有可用模型。</div>';
      return;
    }
    grid.innerHTML = list.map((m) => {
      const sel = m.id === cur;
      const caps = Array.isArray(m.capabilities) ? m.capabilities.filter(Boolean) : [];
      const specs = [];
      if (m.context != null) specs.push('上下文 ' + esc(m.context));
      if (m.output != null) specs.push('输出 ' + esc(m.output));
      const badges = m.free ? '<span class="badge free">FREE</span>' : '';
      return '<button type="button" class="model-card' + (sel ? ' selected' : '') + '" data-model-id="' + esc(m.id) + '" aria-pressed="' + sel + '">' +
        '<span class="model-top"><span><span class="model-name">' + esc(m.name || m.id) + '</span><br><span class="model-id">' + esc(m.id) + '</span></span>' +
        '<span class="model-badges">' + badges + '</span></span>' +
        (specs.length ? '<span class="model-specs">' + specs.map((s) => '<span>' + s + '</span>').join('') + '</span>' : '') +
        (caps.length ? '<span class="model-caps">' + caps.map((c) => '<span class="cap-chip">' + esc(c) + '</span>').join('') + '</span>' : '') +
        (m.note ? '<span class="model-note">' + esc(m.note) + '</span>' : '') +
        '</button>';
    }).join('');
    grid.querySelectorAll('.model-card').forEach((card) => {
      card.addEventListener('click', () => selectPrimaryModel(card.dataset.modelId));
    });
  }

  function selectPrimaryModel(id) {
    if (!id || state.config.model.model === id) return;
    state.config.model.model = id;
    state.config.model.fallback = state.config.model.fallback.filter((x) => x !== id);
    markDirty();
    renderModelGrid();
    renderFallback();
    renderTopbar();
    renderOverview();
  }

  function fallbackCandidates() {
    const cur = state.config.model.model;
    const used = new Set([cur, ...state.config.model.fallback]);
    return state.models.filter((m) => m && m.id && !used.has(m.id));
  }

  function renderFallback() {
    const listEl = $('fallbackList');
    const cfg = state.config;
    const items = [];
    items.push('<li class="fallback-item primary-item"><span class="fallback-name">' + esc(cfg.model.model || '（未选择）') + '</span><span class="badge primary">主模型</span></li>');
    cfg.model.fallback.forEach((id, idx) => {
      const n = cfg.model.fallback.length;
      items.push('<li class="fallback-item"><span class="fallback-name" title="' + esc(id) + '">' + esc(id) + '</span>' +
        '<span class="fallback-actions">' +
        '<button type="button" class="mini-btn" data-act="up" data-idx="' + idx + '" title="上移" aria-label="上移"' + (idx === 0 ? ' disabled' : '') + '>↑</button>' +
        '<button type="button" class="mini-btn" data-act="down" data-idx="' + idx + '" title="下移" aria-label="下移"' + (idx === n - 1 ? ' disabled' : '') + '>↓</button>' +
        '<button type="button" class="mini-btn danger" data-act="remove" data-idx="' + idx + '" title="移除" aria-label="移除">×</button>' +
        '</span></li>');
    });
    listEl.innerHTML = items.join('');
    listEl.querySelectorAll('.mini-btn').forEach((b) => {
      b.addEventListener('click', () => {
        const i = Number(b.dataset.idx);
        const fb = state.config.model.fallback;
        const act = b.dataset.act;
        if (act === 'up' && i > 0) { [fb[i - 1], fb[i]] = [fb[i], fb[i - 1]]; }
        else if (act === 'down' && i < fb.length - 1) { [fb[i + 1], fb[i]] = [fb[i], fb[i + 1]]; }
        else if (act === 'remove') { fb.splice(i, 1); }
        else return;
        markDirty();
        renderFallback();
      });
    });

    const sel = $('fallbackAddSelect');
    const cands = fallbackCandidates();
    sel.innerHTML = cands.length
      ? cands.map((m) => '<option value="' + esc(m.id) + '">' + esc((m.name || m.id) + (m.free ? ' · FREE' : '')) + ' — ' + esc(m.id) + '</option>').join('')
      : '<option value="">没有更多可选模型</option>';
    sel.disabled = !cands.length;
    $('fallbackAddBtn').disabled = !cands.length;

    const chain = [cfg.model.model || '（未选择）'].concat(cfg.model.fallback).join(' → ');
    $('fallbackPreview').textContent = '请求顺序：' + chain;
  }

  function renderModelFields() {
    const m = state.config.model;
    $('baseUrl').value = m.base_url || '';
    $('apiKey').value = m.api_key || '';
    const effortSel = $('effort');
    if (![...effortSel.options].some((o) => o.value === m.effort)) {
      const opt = document.createElement('option');
      opt.value = m.effort; opt.textContent = m.effort;
      effortSel.appendChild(opt);
    }
    effortSel.value = m.effort || 'low';
    $('timeoutInput').value = String(m.timeout_secs ?? 45);
  }

  function initModels() {
    $('fallbackAddBtn').addEventListener('click', () => {
      const id = $('fallbackAddSelect').value;
      if (!id) return;
      if (id === state.config.model.model || state.config.model.fallback.includes(id)) { toast('该模型已在链路中', 'error'); return; }
      state.config.model.fallback.push(id);
      markDirty();
      renderFallback();
    });
    $('baseUrl').addEventListener('input', (e) => { state.config.model.base_url = e.target.value; markDirty(); });
    $('apiKey').addEventListener('input', (e) => { state.config.model.api_key = e.target.value; markDirty(); });
    $('toggleKey').addEventListener('click', () => {
      const input = $('apiKey');
      const show = input.type === 'password';
      input.type = show ? 'text' : 'password';
      $('toggleKey').textContent = show ? '隐藏' : '显示';
    });
    $('effort').addEventListener('change', (e) => { state.config.model.effort = e.target.value; markDirty(); });
    $('timeoutInput').addEventListener('input', (e) => {
      const raw = e.target.value;
      const n = Number(raw);
      if (raw === '' || !Number.isFinite(n)) return;
      const v = clamp(Math.round(n), 1, 600);
      state.config.model.timeout_secs = v;
      const t = clamp(v, 10, 120);
      $('timeoutRange').value = String(t);
      $('timeoutVal').textContent = String(v);
      markDirty();
    });
    $('timeoutInput').addEventListener('blur', (e) => {
      const v = clamp(Math.round(num(e.target.value, 45)), 1, 600);
      state.config.model.timeout_secs = v;
      e.target.value = String(v);
      $('timeoutRange').value = String(clamp(v, 10, 120));
      $('timeoutVal').textContent = String(v);
    });
    $('pingBtn').addEventListener('click', () => pingModel($('pingBtn'), $('pingResult')));
  }

  /* ---------- Prompt panel ---------- */
  function updateCharCounts() {
    $('agentCount').textContent = String([...($('agentSystem').value || '')].length);
    $('cmdCount').textContent = String([...($('cmdSystem').value || '')].length);
    $('fixCount').textContent = String([...($('fixSystem').value || '')].length);
  }
  function renderPromptFields() {
    $('agentSystem').value = state.config.prompt.agent_system || '';
    $('cmdSystem').value = state.config.prompt.cmd_system || '';
    $('fixSystem').value = state.config.prompt.fix_system || '';
    updateCharCounts();
  }
  function initPrompt() {
    $('agentSystem').addEventListener('input', (e) => {
      state.config.prompt.agent_system = e.target.value;
      updateCharCounts();
      markDirty();
    });
    $('cmdSystem').addEventListener('input', (e) => {
      state.config.prompt.cmd_system = e.target.value;
      updateCharCounts();
      markDirty();
    });
    $('fixSystem').addEventListener('input', (e) => {
      state.config.prompt.fix_system = e.target.value;
      updateCharCounts();
      markDirty();
    });
    $('agentResetBtn').addEventListener('click', () => {
      state.config.prompt.agent_system = defaults().prompt.agent_system;
      renderPromptFields();
      markDirty();
      toast('已恢复默认的任务代理模板');
    });
    $('cmdResetBtn').addEventListener('click', () => {
      state.config.prompt.cmd_system = defaults().prompt.cmd_system;
      renderPromptFields();
      markDirty();
      toast('已恢复默认的命令生成模板');
    });
    $('fixResetBtn').addEventListener('click', () => {
      state.config.prompt.fix_system = defaults().prompt.fix_system;
      renderPromptFields();
      markDirty();
      toast('已恢复默认的报错修复模板');
    });
  }

  /* ---------- Triggers panel ---------- */
  function renderPrefixChips() {
    const list = state.config.triggers.ignore_prefixes;
    const box = $('prefixList');
    if (!list.length) {
      box.innerHTML = '<div class="empty-note">还没有忽略前缀，所有输入都会按中文/英文规则判断。</div>';
      return;
    }
    box.innerHTML = list.map((p, i) => {
      const shown = esc(p).replace(/ /g, '␣').replace(/\t/g, '⇥');
      const trailing = /\s$/.test(p) ? '<span class="space-hint">尾部空白</span>' : '';
      return '<span class="prefix-chip" title="' + esc(JSON.stringify(p)) + '"><code>' + shown + '</code>' + trailing +
        '<button type="button" data-idx="' + i + '" aria-label="移除前缀 ' + esc(p) + '" title="移除">×</button></span>';
    }).join('');
    box.querySelectorAll('button').forEach((b) => {
      b.addEventListener('click', () => {
        state.config.triggers.ignore_prefixes.splice(Number(b.dataset.idx), 1);
        markDirty();
        renderPrefixChips();
        scheduleTriggerCheck();
      });
    });
  }

  function renderTriggerControls() {
    const t = state.config.triggers;
    $('trigChinese').checked = !!t.chinese;
    const w = clamp(Math.round(num(t.english_min_words, 3)), 1, 8);
    $('englishWordsRange').value = String(w);
    $('englishWordsVal').textContent = String(w);
    renderPrefixChips();
  }

  function addPrefix() {
    const input = $('prefixInput');
    const val = input.value;
    if (val === '') { toast('请输入前缀内容', 'error'); input.focus(); return; }
    if (state.config.triggers.ignore_prefixes.includes(val)) { toast('该前缀已存在', 'error'); input.select(); return; }
    state.config.triggers.ignore_prefixes.push(val);
    input.value = '';
    markDirty();
    renderPrefixChips();
    scheduleTriggerCheck();
    input.focus();
  }

  function initTriggers() {
    $('trigChinese').addEventListener('change', (e) => {
      state.config.triggers.chinese = e.target.checked;
      markDirty();
      scheduleTriggerCheck();
    });
    $('englishWordsRange').addEventListener('input', (e) => {
      const v = clamp(Math.round(Number(e.target.value) || 3), 1, 8);
      state.config.triggers.english_min_words = v;
      $('englishWordsVal').textContent = String(v);
      markDirty();
      scheduleTriggerCheck();
    });
    $('prefixAddBtn').addEventListener('click', addPrefix);
    $('prefixInput').addEventListener('keydown', (e) => {
      if (e.key === 'Enter') { e.preventDefault(); addPrefix(); }
    });
    $('prefixResetBtn').addEventListener('click', () => {
      state.config.triggers.ignore_prefixes = defaults().triggers.ignore_prefixes;
      markDirty();
      renderTriggerControls();
      scheduleTriggerCheck();
      toast('已恢复默认的忽略前缀');
    });
    $('triggerTestBtn').addEventListener('click', () => runTriggerCheck());
    $('triggerTestInput').addEventListener('input', scheduleTriggerCheck);
  }

  function scheduleTriggerCheck() {
    clearTimeout(state.triggerTimer);
    const input = $('triggerTestInput').value;
    if (!input) {
      state.triggerSeq++;
      renderVerdict('idle', '等待输入', '输入后将自动判断；也可以点击「试跑」。');
      return;
    }
    state.triggerTimer = setTimeout(() => runTriggerCheck(), 320);
  }

  function renderVerdict(kind, badge, reason) {
    const el = $('triggerVerdict');
    el.className = 'verdict ' + kind;
    el.innerHTML = '<span class="verdict-badge">' + esc(badge) + '</span><span class="verdict-reason">' + esc(reason) + '</span>';
  }

  async function runTriggerCheck() {
    const input = $('triggerTestInput').value;
    if (!input) {
      renderVerdict('idle', '等待输入', '输入后将自动判断；也可以点击「试跑」。');
      return;
    }
    const seq = ++state.triggerSeq;
    renderVerdict('idle', '判断中…', '正在调用 /api/triggers/check');
    try {
      const res = await api('/api/triggers/check', { body: { input, triggers: clone(state.config.triggers) } });
      if (seq !== state.triggerSeq) return;
      if (res.intercept) renderVerdict('intercept', '会拦截 → 请求模型', res.reason || '命中触发规则');
      else renderVerdict('pass', '直接执行 → 放行', res.reason || '未命中触发规则');
    } catch (err) {
      if (seq !== state.triggerSeq) return;
      renderVerdict('error', '检查失败', err.message);
    }
  }

  /* ---------- Playground ---------- */
  function setPgMode(mode) {
    state.pgMode = mode === 'fix' ? 'fix' : 'cmd';
    document.querySelectorAll('.seg-btn').forEach((b) => b.classList.toggle('active', b.dataset.mode === state.pgMode));
    $('pgCmdFields').classList.toggle('hidden', state.pgMode !== 'cmd');
    $('pgFixFields').classList.toggle('hidden', state.pgMode !== 'fix');
  }

  function renderPlayground() {
    setPgMode(state.pgMode);
    if (state.pgError && !state.pgResult) {
      $('pgResultMeta').textContent = '尚未运行';
      $('pgResult').innerHTML = '<div class="error-box"><strong>请求未完成</strong>' + esc(state.pgError) + '</div>';
      return;
    }
    const res = state.pgResult;
    if (!res) return;
    const ok = res.ok !== false;
    const box = $('pgResult');
    const parts = ['<div class="result-grid">'];
    if (res.model) parts.push('<div class="result-meta"><span class="ink-pill">模型：' + esc(res.model) + '</span><span class="ink-pill">耗时：' + esc(fmtMs(res.latency_ms)) + '</span></div>');
    if (ok && res.command) {
      parts.push('<div class="terminal"><div class="terminal-bar"><span class="terminal-dot"></span><span class="terminal-dot"></span><span class="terminal-dot"></span><span class="terminal-title">oc-nl — generated command</span></div>' +
        '<div class="terminal-body"><span class="terminal-prompt">$</span><pre class="terminal-cmd" id="pgCmdText">' + esc(res.command) + '</pre>' +
        '<button type="button" class="terminal-copy" id="pgCopyBtn">复制</button></div></div>');
    }
    if (res.reason) parts.push('<p class="result-reason"><strong>说明：</strong>' + esc(res.reason) + '</p>');
    if (!ok) parts.push('<div class="error-box"><strong>模型调用失败</strong>' + esc(res.error || '未知错误') + '</div>');
    const attempts = Array.isArray(res.attempts) ? res.attempts : [];
    if (attempts.length) {
      parts.push('<div><div class="section-cap"><span class="cap-tag">ATTEMPTS</span><span>尝试时间线</span></div><ol class="timeline">' +
        attempts.map((a, i) => '<li class="timeline-item ' + (a.ok ? 'ok' : 'fail') + '"><span class="timeline-idx">#' + (i + 1) + '</span>' +
          '<span class="timeline-model">' + esc(a.model || '—') + '</span><span class="stamp ' + (a.ok ? 'ok' : 'fail') + '">' + (a.ok ? 'OK' : 'FAIL') + '</span>' +
          '<span class="timeline-lat">' + esc(fmtMs(a.latency_ms)) + '</span>' +
          (a.error ? '<span class="timeline-err">' + esc(a.error) + '</span>' : '') + '</li>').join('') +
        '</ol></div>');
    }
    parts.push('</div>');
    box.innerHTML = parts.join('');
    const copyBtn = $('pgCopyBtn');
    if (copyBtn) copyBtn.addEventListener('click', () => copyText(res.command || ''));
  }

  async function copyText(text) {
    try {
      if (navigator.clipboard && window.isSecureContext !== false) {
        await navigator.clipboard.writeText(text);
      } else {
        const ta = document.createElement('textarea');
        ta.value = text; ta.style.position = 'fixed'; ta.style.opacity = '0';
        document.body.appendChild(ta); ta.select();
        const ok = document.execCommand('copy');
        document.body.removeChild(ta);
        if (!ok) throw new Error('execCommand failed');
      }
      toast('命令已复制到剪贴板');
    } catch (_) {
      toast('复制失败，请手动选中命令复制', 'error');
    }
  }

  async function refreshLogs(opts = {}) {
    try {
      const d = await api('/api/logs');
      state.logs = { entries: Array.isArray(d.entries) ? d.entries : [], stats: d.stats && typeof d.stats === 'object' ? d.stats : { total: 0, ok: 0, fail: 0, avg_latency_ms: 0, by_model: [] } };
      state.logsError = null;
      renderLogs();
      renderOverview();
      if (opts.announce) toast('日志已刷新');
    } catch (err) {
      state.logsError = err.message;
      renderLogs();
      toast('刷新日志失败：' + err.message, 'error');
    }
  }

  async function runPlayground() {
    const mode = state.pgMode;
    const cwd = $('pgCwd').value.trim() || '/root';
    let body;
    if (mode === 'cmd') {
      const prompt = $('pgPrompt').value.trim();
      if (!prompt) { toast('请先输入自然语言描述', 'error'); $('pgPrompt').focus(); return; }
      body = { mode: 'cmd', prompt, cmd: '', exit_code: 0, note: '', cwd };
    } else {
      const cmd = $('pgFixCmd').value.trim();
      if (!cmd) { toast('请填写上一条命令', 'error'); $('pgFixCmd').focus(); return; }
      const exitCode = Number($('pgFixExit').value);
      body = { mode: 'fix', prompt: '', cmd, exit_code: Number.isFinite(exitCode) ? Math.round(exitCode) : 127, note: $('pgFixNote').value, cwd };
    }
    const btn = $('pgRunBtn');
    btn.disabled = true;
    $('pgSpinner').classList.remove('hidden');
    $('pgRunLabel').textContent = '请求中…';
    $('pgResultMeta').textContent = '请求中…';
    try {
      const res = await api('/api/test', { body });
      state.pgResult = res;
      state.pgError = null;
      $('pgResultMeta').textContent = (res.ok !== false ? '成功' : '失败') + ' · ' + fmtMs(res.latency_ms);
      renderPlayground();
      if (res.ok !== false) toast('测试完成 · ' + fmtMs(res.latency_ms));
      else toast('测试返回失败：' + (res.error || '未知错误'), 'error');
    } catch (err) {
      const data = err.data && typeof err.data === 'object' ? err.data : null;
      state.pgResult = data;
      state.pgError = err.message;
      $('pgResultMeta').textContent = '失败';
      renderPlayground();
      toast('测试失败：' + err.message, 'error');
    } finally {
      btn.disabled = false;
      $('pgSpinner').classList.add('hidden');
      $('pgRunLabel').textContent = '运行测试';
      refreshLogs();
    }
  }

  function initPlayground() {
    document.querySelectorAll('.seg-btn').forEach((b) => b.addEventListener('click', () => setPgMode(b.dataset.mode)));
    $('pgRunBtn').addEventListener('click', runPlayground);
    $('pgCwd').addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); runPlayground(); } });
  }

  /* ---------- Logs panel ---------- */
  function fmtTime(entry) {
    if (entry && entry.time) return String(entry.time);
    const ts = Number(entry && entry.ts);
    if (Number.isFinite(ts) && ts > 0) {
      const d = new Date(ts < 1e12 ? ts * 1000 : ts);
      return pad2(d.getMonth() + 1) + '-' + pad2(d.getDate()) + ' ' + pad2(d.getHours()) + ':' + pad2(d.getMinutes()) + ':' + pad2(d.getSeconds());
    }
    return '—';
  }

  function renderLogs() {
    const st = (state.logs && state.logs.stats) || {};
    const entries = state.logs && Array.isArray(state.logs.entries) ? state.logs.entries : [];
    const total = num(st.total, entries.length), ok = num(st.ok, 0), fail = num(st.fail, 0);
    $('logStatTotal').textContent = String(total);
    $('logStatOk').textContent = String(ok);
    $('logStatFail').textContent = String(fail);
    $('logStatLatency').textContent = total > 0 && st.avg_latency_ms != null ? fmtMs(st.avg_latency_ms) : '—';
    $('logRecentCount').textContent = entries.length + ' 条';

    const bars = $('modelBars');
    const byModel = Array.isArray(st.by_model) ? st.by_model.filter((b) => b && b.model) : [];
    if (state.logsError && !state.logs) {
      bars.innerHTML = '<div class="empty-note">加载日志失败：' + esc(state.logsError) + '</div>';
    } else if (!byModel.length) {
      bars.innerHTML = '<div class="empty-note">暂无统计数据。' + (state.logsError ? '（上次刷新失败：' + esc(state.logsError) + '）' : '') + '</div>';
    } else {
      const max = Math.max(1, ...byModel.map((b) => num(b.count, 0)));
      bars.innerHTML = byModel.map((b) => {
        const count = num(b.count, 0), okc = num(b.ok, 0);
        const pct = Math.max(4, Math.round((count / max) * 100));
        return '<div class="bar-row"><span class="bar-name" title="' + esc(b.model) + '">' + esc(b.model) + '</span>' +
          '<div class="bar-track" title="' + esc(b.model) + '"><div class="bar-fill' + (count > 0 && okc === count ? ' all-ok' : '') + '" style="width:' + pct + '%"></div></div>' +
          '<span class="bar-count"><b>' + count + '</b> 次 · 成功 ' + okc + '</span></div>';
      }).join('');
    }

    const rows = $('logRows');
    if (!entries.length) {
      rows.innerHTML = '<div class="empty-note">' + (state.logsError && !state.logs ? '加载日志失败：' + esc(state.logsError) : '还没有日志。去测试台跑一次试试吧。') + '</div>';
      return;
    }
    rows.innerHTML = entries.map((e) => {
      const mode = String(e.mode || 'cmd').toLowerCase();
      const okFlag = !!e.ok;
      const modeCls = mode === 'fix' ? ' fix' : (mode === 'agent' ? ' agent' : '');
      return '<div class="log-row">' +
        '<div class="log-time">' + esc(fmtTime(e)) + '</div>' +
        '<div class="log-main"><div class="log-top">' +
          '<span class="stamp mode' + modeCls + '">' + esc(mode) + '</span>' +
          '<span class="stamp ' + (okFlag ? 'ok' : 'fail') + '">' + (okFlag ? 'OK' : 'FAIL') + '</span>' +
          '<span class="log-model">' + esc(e.model || '—') + '</span>' +
          '<span class="log-lat">' + esc(fmtMs(e.latency_ms)) + '</span>' +
        '</div>' +
        '<div class="log-preview">' + (String(e.preview || '').trim() ? esc(e.preview) : '<span class="hint-text">（无预览）</span>') + '</div>' +
        (e.error ? '<div class="log-error">⚠ ' + esc(e.error) + '</div>' : '') +
        '</div>' +
        '<div class="log-side"></div>' +
      '</div>';
    }).join('');
  }

  function initLogs() {
    $('refreshLogsBtn').addEventListener('click', () => refreshLogs({ announce: true }));
    $('clearLogsBtn').addEventListener('click', async () => {
      if (!window.confirm('确定清空全部调用日志吗？此操作不可撤销。')) return;
      const btn = $('clearLogsBtn');
      btn.disabled = true;
      try {
        await api('/api/logs/clear', { body: {} });
        state.logs = { entries: [], stats: { total: 0, ok: 0, fail: 0, avg_latency_ms: 0, by_model: [] } };
        state.logsError = null;
        renderLogs();
        renderOverview();
        toast('日志已清空');
      } catch (err) {
        toast('清空日志失败：' + err.message, 'error');
      } finally {
        btn.disabled = false;
      }
    });
  }

  /* ---------- Save / reset / backup ---------- */
  let saving = false;
  async function saveConfig() {
    if (saving || !state.config) return;
    saving = true;
    const btn = $('saveBtn');
    btn.disabled = true;
    try {
      const res = await api('/api/config', { method: 'PUT', body: clone(state.config) });
      state.config = normalizeConfig(res.config || state.config, state.meta && state.meta.defaults);
      state.dirty = false;
      renderAll();
      toast('配置已保存');
    } catch (err) {
      toast('保存失败：' + err.message, 'error');
    } finally {
      saving = false;
      btn.disabled = false;
    }
  }

  async function resetConfig(confirmMsg) {
    if (!window.confirm(confirmMsg)) return;
    try {
      const res = await api('/api/config/reset', { method: 'POST', body: {} });
      state.config = normalizeConfig(res.config, state.meta && state.meta.defaults);
      state.dirty = false;
      renderAll();
      scheduleTriggerCheck();
      toast('已恢复为默认配置');
    } catch (err) {
      toast('恢复默认失败：' + err.message, 'error');
    }
  }

  function exportConfig() {
    try {
      const blob = new Blob([JSON.stringify(state.config, null, 2) + '\n'], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const a = document.createElement('a');
      a.href = url;
      a.download = 'oc-nl-config.json';
      document.body.appendChild(a);
      a.click();
      document.body.removeChild(a);
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      toast('配置已导出为 oc-nl-config.json');
    } catch (err) {
      toast('导出失败：' + err.message, 'error');
    }
  }

  async function importConfigFile(file) {
    if (!file) return;
    try {
      const text = await file.text();
      let parsed;
      try { parsed = JSON.parse(text); } catch (_) { throw new Error('文件不是合法的 JSON'); }
      if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('配置必须是 JSON 对象');
      const next = normalizeConfig(parsed, state.meta && state.meta.defaults);
      const res = await api('/api/config', { method: 'PUT', body: next });
      state.config = normalizeConfig(res.config || next, state.meta && state.meta.defaults);
      state.dirty = false;
      renderAll();
      scheduleTriggerCheck();
      toast('已导入配置：' + file.name);
    } catch (err) {
      toast('导入失败：' + err.message, 'error');
    }
  }

  function renderAbout() {
    const meta = state.meta || {};
    $('aboutVersion').textContent = meta.version != null ? 'v' + meta.version : '—';
    $('aboutBinary').textContent = meta.binary || '—';
    $('aboutPath').textContent = meta.config_path || '—';
  }

  function initAbout() {
    $('exportBtn').addEventListener('click', exportConfig);
    $('importBtn').addEventListener('click', () => $('importFile').click());
    $('importFile').addEventListener('change', (e) => {
      const f = e.target.files && e.target.files[0];
      e.target.value = '';
      importConfigFile(f);
    });
    $('resetAllBtn').addEventListener('click', () => resetConfig('确定重置全部配置为默认值吗？当前自定义设置会被覆盖。'));
  }

  /* ---------- Global render + boot ---------- */
  function renderAll() {
    if (!state.config) return;
    renderTopbar();
    renderOverview();
    renderModelGrid();
    renderFallback();
    renderModelFields();
    renderPromptFields();
    renderTriggerControls();
    renderPlayground();
    renderLogs();
    renderStatChipsFromModels();
    renderAbout();
  }

  function init() {
    initTabs();
    initOverview();
    initModels();
    initPrompt();
    initTriggers();
    initPlayground();
    initLogs();
    initAbout();
    $('saveBtn').addEventListener('click', saveConfig);
    $('resetBtn').addEventListener('click', () => resetConfig('确定恢复默认配置吗？当前未保存与已保存的自定义设置都会被覆盖。'));
    window.addEventListener('beforeunload', (e) => {
      if (!state.dirty) return;
      e.preventDefault();
      e.returnValue = '';
    });
    document.addEventListener('keydown', (e) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        saveConfig();
      }
    });
    loadAll();
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', init);
  else init();
})();
