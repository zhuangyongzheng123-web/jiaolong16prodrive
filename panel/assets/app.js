(function () {
  'use strict';

  const app = document.getElementById('app');
  const main = document.getElementById('main');
  const pages = Array.from(document.querySelectorAll('.page'));
  const navItems = Array.from(document.querySelectorAll('.nav-item'));
  const pageTitle = document.getElementById('pageTitle');
  const pageSubtitle = document.getElementById('pageSubtitle');
  const statusText = document.getElementById('statusText');
  const footnote = document.getElementById('footnote');
  const freshWrap = document.getElementById('freshWrap');
  const versionText = document.getElementById('versionText');
  const themeToggle = document.getElementById('themeToggle');
  const cardsEl = document.getElementById('cards');
  const firmwareChoices = document.getElementById('firmwareChoices');
  const firmwareEmpty = document.getElementById('firmwareEmpty');
  const firmwareSub = document.getElementById('firmwareSub');
  const linuxChoices = document.getElementById('linuxChoices');
  const linuxEmpty = document.getElementById('linuxEmpty');
  const linuxSub = document.getElementById('linuxSub');
  const overviewInfo = document.getElementById('overviewInfo');
  const perfFirmwareChoices = document.getElementById('perfFirmwareChoices');
  const perfFirmwareHint = document.getElementById('perfFirmwareHint');
  const perfLinuxChoices = document.getElementById('perfLinuxChoices');
  const perfLinuxHint = document.getElementById('perfLinuxHint');
  const cpuBoostChoices = document.getElementById('cpuBoostChoices');
  const cpuBoostHint = document.getElementById('cpuBoostHint');
  const cpuLimitInput = document.getElementById('cpuLimitInput');
  const cpuLimitHint = document.getElementById('cpuLimitHint');
  const cpuLimitCurrent = document.getElementById('cpuLimitCurrent');
  const cpuLimitApply = document.getElementById('cpuLimitApply');
  const cpuLimitDefault = document.getElementById('cpuLimitDefault');
  const fanTest8 = document.getElementById('fanTest8');
  const fanTest30 = document.getElementById('fanTest30');
  const fanTestReasons = document.getElementById('fanTestReasons');
  const perfSensors = document.getElementById('perfSensors');
  const perfUpdated = document.getElementById('perfUpdated');
  const brightnessBadge = document.getElementById('brightnessBadge');
  const brightnessRange = document.getElementById('brightnessRange');
  const brightnessValue = document.getElementById('brightnessValue');
  const brightnessApply = document.getElementById('brightnessApply');
  const brightnessHint = document.getElementById('brightnessHint');
  const chargeBadge = document.getElementById('chargeBadge');
  const chargeSelect = document.getElementById('chargeSelect');
  const chargeApply = document.getElementById('chargeApply');
  const chargeHint = document.getElementById('chargeHint');
  const kbdBadge = document.getElementById('kbdBadge');
  const kbdLevelChoices = document.getElementById('kbdLevelChoices');
  const kbdEffectChoices = document.getElementById('kbdEffectChoices');
  const kbdEffectHint = document.getElementById('kbdEffectHint');
  const kbdColorPicker = document.getElementById('kbdColorPicker');
  const kbdColorHex = document.getElementById('kbdColorHex');
  const kbdColorApply = document.getElementById('kbdColorApply');
  const kbdColorHint = document.getElementById('kbdColorHint');
  const cameraBadge = document.getElementById('cameraBadge');
  const cameraStatus = document.getElementById('cameraStatus');
  const cameraOn = document.getElementById('cameraOn');
  const cameraOff = document.getElementById('cameraOff');
  const fnLockBadge = document.getElementById('fnLockBadge');
  const fnLockOn = document.getElementById('fnLockOn');
  const fnLockOff = document.getElementById('fnLockOff');
  const muxBadge = document.getElementById('muxBadge');
  const muxReport = document.getElementById('muxReport');
  const muxPending = document.getElementById('muxPending');
  const muxModes = document.getElementById('muxModes');
  const muxHelper = document.getElementById('muxHelper');
  const muxBios = document.getElementById('muxBios');
  const muxRefresh = document.getElementById('muxRefresh');
  const gpuAppsMessage = document.getElementById('gpuAppsMessage');
  const gpuTargetChoices = document.getElementById('gpuTargetChoices');
  const gpuAppSelect = document.getElementById('gpuAppSelect');
  const gpuLaunchApp = document.getElementById('gpuLaunchApp');
  const gpuCommandInput = document.getElementById('gpuCommandInput');
  const gpuLaunchCommand = document.getElementById('gpuLaunchCommand');
  const gpuAppsRefresh = document.getElementById('gpuAppsRefresh');
  const gpuCheckBtn = document.getElementById('gpuCheckBtn');
  const gpuCheckMessage = document.getElementById('gpuCheckMessage');
  const gpuCheckGrid = document.getElementById('gpuCheckResult');
  const moduleBadge = document.getElementById('moduleBadge');
  const moduleToggle = document.getElementById('moduleToggle');
  const moduleStatus = document.getElementById('moduleStatus');
  const moduleParams = document.getElementById('moduleParams');
  const diagRefresh = document.getElementById('diagRefresh');
  const diagnostics = document.getElementById('diagnostics');
  const oemEvent = document.getElementById('oemEvent');
  const oemRegisters = document.getElementById('oemRegisters');
  const coolingRegisters = document.getElementById('coolingRegisters');
  const extrasPath = document.getElementById('extrasPath');
  const extrasRules = document.getElementById('extrasRules');
  const extrasClassInput = document.getElementById('extrasClassInput');
  const extrasModeSelect = document.getElementById('extrasModeSelect');
  const extrasAddRule = document.getElementById('extrasAddRule');
  const extrasWindows = document.getElementById('extrasWindows');
  const extrasWindowsMessage = document.getElementById('extrasWindowsMessage');
  const extrasWindowsRefresh = document.getElementById('extrasWindowsRefresh');
  const extrasLoginBrightness = document.getElementById('extrasLoginBrightness');
  const extrasReset = document.getElementById('extrasReset');
  const extrasSave = document.getElementById('extrasSave');
  const extrasMessage = document.getElementById('extrasMessage');
  const voiceBadge = document.getElementById('voiceBadge');
  const voiceStatus = document.getElementById('voiceStatus');
  const voiceToggle = document.getElementById('voiceToggle');
  const cinnamonButtons = document.getElementById('cinnamonButtons');
  const toastWrap = document.getElementById('toastWrap');
  const muxModal = document.getElementById('muxModal');
  const muxModalTitle = document.getElementById('muxModalTitle');
  const muxModalBody = document.getElementById('muxModalBody');
  const muxModalCancel = document.getElementById('muxModalCancel');
  const muxModalConfirm = document.getElementById('muxModalConfirm');

  const TOKEN_META = document.querySelector('meta[name="jiaolong-token"]');
  const TOKEN = TOKEN_META ? TOKEN_META.getAttribute('content') : '';
  const POLL_MS = 2000;
  const SPARK_H = 20;
  const reducedMotion = !!(window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches);

  const PAGE_META = {
    overview: { title: '总览', subtitle: '查看硬件读数和当前档位' },
    performance: { title: '性能与散热', subtitle: '电源模式、CPU 加速与频率上限、风扇测试' },
    lighting: { title: '灯光与电池', subtitle: '内屏亮度、充电上限、键盘灯效、摄像头与 Fn 锁' },
    gpu: { title: '显卡', subtitle: 'MUX 模式、应用选卡与渲染器检查' },
    advanced: { title: '高级', subtitle: '内核模块、系统诊断、应用联动与人声均衡' }
  };

  const CINNAMON_PANELS = [
    ['display', '显示与刷新率'],
    ['mouse', '鼠标与触控板'],
    ['keyboard', '键盘与快捷键'],
    ['sound', '声音'],
    ['power', '电源管理'],
    ['color', '色彩管理']
  ];

  let currentPage = 'overview';
  let state = null;
  let busy = false;
  let polling = false;
  let pollTimer = null;
  let freshTimer = null;

  let gpuMux = null;
  let gpuMuxLoading = false;
  let gpuApps = null;
  let gpuAppsLoading = false;
  let selectedGpu = 'amd';
  let gpuCheckResult = null;
  let gpuCheckLoading = false;
  let extrasWindowData = null;
  let extrasWindowsLoading = false;
  let extrasDraft = null;
  let extrasDraftSig = '';
  let modalPlan = null;

  const cardState = new Map();

  /* Theme */
  const THEME_KEY = 'jiaolong-panel-theme';
  const queryTheme = new URLSearchParams(window.location.search).get('theme');
  function readTheme() {
    if (queryTheme === 'light' || queryTheme === 'dark') return queryTheme;
    try {
      return localStorage.getItem(THEME_KEY) === 'light' ? 'light' : 'dark';
    } catch (error) {
      return 'dark';
    }
  }
  function setTheme(theme) {
    app.dataset.theme = theme;
    try {
      localStorage.setItem(THEME_KEY, theme);
    } catch (error) {
      /* storage unavailable */
    }
  }
  setTheme(readTheme());
  themeToggle.addEventListener('click', function () {
    setTheme(app.dataset.theme === 'dark' ? 'light' : 'dark');
  });

  /* Helpers */
  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = text;
    return node;
  }

  function toast(message, kind) {
    if (!message) return;
    const node = el('div', 'toast ' + (kind || ''), message);
    toastWrap.appendChild(node);
    setTimeout(function () {
      if (node.parentNode) node.parentNode.removeChild(node);
    }, 4600);
  }

  function pyRound(value) {
    const floor = Math.floor(value);
    const diff = value - floor;
    if (Math.abs(diff - 0.5) < 1e-9) {
      return floor % 2 === 0 ? floor : floor + 1;
    }
    return Math.round(value);
  }

  function formatKhz(value) {
    if (value === null || value === undefined) return '—';
    return Number(value).toLocaleString('en-US') + ' kHz';
  }

  function uniqueList(list) {
    const out = [];
    (list || []).forEach(function (item) {
      if (out.indexOf(item) === -1) out.push(item);
    });
    return out;
  }

  async function apiGet(path) {
    const response = await fetch(path, {
      cache: 'no-store',
      headers: { 'X-Jiaolong-Token': TOKEN }
    });
    let data = null;
    try { data = await response.json(); } catch (error) { /* ignore */ }
    if (!response.ok) {
      const message = data && data.message ? data.message : '请求失败（HTTP ' + response.status + '）';
      throw new Error(message);
    }
    return data;
  }

  async function apiPost(path, body) {
    const response = await fetch(path, {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        'X-Jiaolong-Token': TOKEN
      },
      body: JSON.stringify(body)
    });
    let data = null;
    try { data = await response.json(); } catch (error) { /* ignore */ }
    if (!response.ok) {
      const message = data && data.message ? data.message : '请求失败（HTTP ' + response.status + '）';
      throw new Error(message);
    }
    return data;
  }

  async function runAction(action, value) {
    if (busy) return null;
    setBusy(true);
    try {
      const result = await apiPost('/api/action', { action: action, value: value === undefined ? null : value });
      if (result && result.message) {
        toast(result.message, result.ok ? 'ok' : 'warn');
      }
      await poll();
      return result;
    } catch (error) {
      toast(error.message || '操作失败。', 'error');
      return null;
    } finally {
      setBusy(false);
    }
  }

  function setBusy(value) {
    busy = !!value;
    app.dataset.busy = busy ? '1' : '0';
    if (state) renderAll();
  }

  /* Sparkline */
  function setSpark(svg, values, domain) {
    const line = svg.querySelector('.line');
    const area = svg.querySelector('.area');
    const dot = svg.querySelector('.dot');
    if (!values || values.length === 0) {
      line.setAttribute('points', '');
      area.setAttribute('d', '');
      dot.setAttribute('opacity', '0');
      return;
    }
    dot.setAttribute('opacity', '1');
    let vals = values.slice();
    if (vals.length === 1) vals = [vals[0], vals[0]];
    const lo = domain[0];
    const hi = domain[1];
    const span = (hi - lo) || 1;
    const pts = vals.map(function (value, index) {
      const x = 4 + (index / (vals.length - 1)) * 70;
      const y = 16 - ((value - lo) / span) * 12;
      return [x, y];
    });
    line.setAttribute(
      'points',
      pts.map(function (point) { return point[0].toFixed(2) + ',' + point[1].toFixed(2); }).join(' ')
    );
    area.setAttribute(
      'd',
      'M' + pts[0][0].toFixed(2) + ',' + pts[0][1].toFixed(2) +
        pts.slice(1).map(function (point) { return ' L' + point[0].toFixed(2) + ',' + point[1].toFixed(2); }).join('') +
        ' L' + pts[pts.length - 1][0].toFixed(2) + ',' + SPARK_H +
        ' L' + pts[0][0].toFixed(2) + ',' + SPARK_H + ' Z'
    );
    dot.setAttribute('cx', pts[pts.length - 1][0].toFixed(2));
    dot.setAttribute('cy', pts[pts.length - 1][1].toFixed(2));
  }

  /* Sensor cards */
  function buildCard(card) {
    const article = el('article', 'card');
    article.dataset.id = card.id;

    const head = el('div', 'card-head');
    const label = el('div', 'card-label', card.label);
    const meta = el('div', 'card-meta');
    head.append(label, meta);

    const valueRow = el('div', 'value-row');
    const stack = el('span', 'value-stack');
    const valueSpan = el('span', 'value-text show');
    stack.appendChild(valueSpan);
    const unit = el('span', 'unit', card.unit);
    valueRow.append(stack, unit);

    const missing = el('div', 'missing', '暂无读数');

    const svgNS = 'http://www.w3.org/2000/svg';
    const svg = document.createElementNS(svgNS, 'svg');
    svg.setAttribute('class', 'spark');
    svg.setAttribute('viewBox', '0 0 78 20');
    svg.setAttribute('aria-hidden', 'true');
    const area = document.createElementNS(svgNS, 'path');
    area.setAttribute('class', 'area');
    const line = document.createElementNS(svgNS, 'polyline');
    line.setAttribute('class', 'line');
    const dot = document.createElementNS(svgNS, 'circle');
    dot.setAttribute('class', 'dot');
    dot.setAttribute('r', '2');
    svg.append(area, line, dot);

    article.append(head, valueRow, missing, svg);
    cardsEl.appendChild(article);

    cardState.set(card.id, {
      el: article,
      meta: meta,
      valueSpan: valueSpan,
      spark: svg,
      displayed: null,
      flashTimer: null,
      sweepTimer: null
    });
  }

  function flashCard(cardNodeState) {
    const node = cardNodeState.el;
    node.classList.remove('flash', 'sweep');
    void node.offsetWidth;
    node.classList.add('flash', 'sweep');
    clearTimeout(cardNodeState.flashTimer);
    clearTimeout(cardNodeState.sweepTimer);
    cardNodeState.flashTimer = setTimeout(function () { node.classList.remove('flash'); }, 420);
    cardNodeState.sweepTimer = setTimeout(function () { node.classList.remove('sweep'); }, 900);
  }

  function updateCard(card) {
    const nodeState = cardState.get(card.id);
    if (!nodeState) return;

    if (card.value === null) {
      nodeState.el.classList.add('is-missing');
      nodeState.meta.textContent = '';
      nodeState.meta.removeAttribute('title');
      nodeState.displayed = null;
      setSpark(nodeState.spark, [], card.domain);
      return;
    }

    nodeState.el.classList.remove('is-missing');
    nodeState.meta.textContent = card.meta || '';
    if (card.meta) nodeState.meta.title = card.meta;
    else nodeState.meta.removeAttribute('title');

    if (nodeState.displayed !== card.value) {
      if (nodeState.displayed !== null && !reducedMotion) flashCard(nodeState);
      nodeState.valueSpan.textContent = card.value;
      nodeState.displayed = card.value;
    }
    setSpark(nodeState.spark, card.series, card.domain);
  }

  function renderCards(cards) {
    if (cardState.size === 0) cards.forEach(buildCard);
    cards.forEach(updateCard);
  }

  /* Choice buttons */
  function renderChoices(container, modes, current, available, onSelect, options) {
    const opts = options || {};
    const signature = JSON.stringify([
      busy,
      available,
      current,
      (modes || []).map(function (mode) { return [mode.key, mode.label]; }),
      opts.disabledKeys || [],
      opts.disabled || false
    ]);
    if (container.dataset.sig === signature) return;
    container.dataset.sig = signature;
    container.replaceChildren();
    if (!available || !modes || modes.length === 0) {
      container.hidden = true;
      return;
    }
    container.hidden = false;
    modes.forEach(function (mode) {
      const button = el('button', 'choice' + (opts.compact ? ' compact' : '') + (mode.key === current ? ' on' : ''), mode.label);
      button.type = 'button';
      if (mode.key === current) button.setAttribute('aria-current', 'true');
      const blocked = busy || opts.disabled || (opts.disabledKeys && opts.disabledKeys.indexOf(mode.key) !== -1);
      button.disabled = !!blocked;
      if (opts.title) button.title = opts.title;
      button.addEventListener('click', function () {
        if (button.disabled) return;
        onSelect(mode.key);
      });
      container.appendChild(button);
    });
  }

  function firmwareModeLabel(key) {
    if (!state) return key;
    const found = (state.firmware_modes || []).find(function (mode) { return mode.key === key; });
    return found ? found.label : key;
  }

  function linuxModeLabel(key) {
    if (!state) return key;
    const found = (state.linux_modes || []).find(function (mode) { return mode.key === key; });
    return found ? found.label : key;
  }

  function infoCell(key, value, wrap) {
    const cell = el('div', 'info-cell');
    cell.append(el('span', 'k', key), el('span', 'v' + (wrap ? ' wrap' : ''), value));
    return cell;
  }

  /* Overview */
  function renderOverview(data) {
    const snapshot = data;
    const firmware = snapshot.firmware;
    const linux = snapshot.linux_power;
    const controls = data.controls;

    app.dataset.state = snapshot.state;
    statusText.textContent = firmware.connected ? '固件已连接' : '固件未连接';
    footnote.textContent = snapshot.note || '';
    footnote.classList.toggle('warn', snapshot.state !== 'normal');
    versionText.textContent = firmware.version ? 'v' + firmware.version : 'v0.2.0';

    renderCards(snapshot.cards);

    renderChoices(
      firmwareChoices,
      snapshot.firmware_modes,
      firmware.mode,
      firmware.connected,
      function (key) { runAction('set_firmware_mode', key); },
      {
        disabled: !controls.firmware_writable,
        disabledKeys: ['custom'],
        title: controls.firmware_writable ? '' : '固件档位当前为只读'
      }
    );
    firmwareEmpty.hidden = firmware.connected && (snapshot.firmware_modes || []).length > 0;
    firmwareSub.textContent = controls.firmware_writable
      ? (firmware.connected ? '固件 EC 档位' : '固件未连接')
      : '固件档位当前为只读';

    renderChoices(
      linuxChoices,
      snapshot.linux_modes,
      linux.mode,
      linux.available,
      function (key) { runAction('set_linux_mode', key); }
    );
    linuxEmpty.hidden = linux.available && (snapshot.linux_modes || []).length > 0;
    linuxSub.textContent = linux.available ? 'power-profiles-daemon' : 'Linux 电源模式不可用';

    overviewInfo.replaceChildren();
    const battery = data.system.battery;
    let batteryText = '未检测到电池';
    if (battery.present) {
      const parts = [];
      if (battery.capacity !== null && battery.capacity !== undefined) parts.push(battery.capacity + '%');
      parts.push(battery.status_label);
      if (battery.power_w !== null && battery.power_w !== undefined) parts.push(battery.power_w.toFixed(1) + ' W');
      batteryText = parts.join(' · ');
    }
    overviewInfo.append(
      infoCell('电池', batteryText),
      infoCell('内屏连接', data.system.displays.length ? data.system.displays.join('、') : '未检测到已连接内屏'),
      infoCell('固件与系统', '固件 ' + (firmware.version ? 'v' + firmware.version : '—') + ' · 内核 ' + (data.system.kernel || '—'))
    );

    freshWrap.classList.remove('show');
    void freshWrap.offsetWidth;
    freshWrap.classList.add('show');
    clearTimeout(freshTimer);
    freshTimer = setTimeout(function () { freshWrap.classList.remove('show'); }, 1500);
  }

  /* Performance */
  function renderPerformance(data) {
    const snapshot = data;
    const controls = data.controls;

    renderChoices(
      perfFirmwareChoices,
      snapshot.firmware_modes,
      snapshot.firmware.mode,
      snapshot.firmware.connected,
      function (key) { runAction('set_firmware_mode', key); },
      {
        disabled: !controls.firmware_writable,
        disabledKeys: ['custom']
      }
    );
    perfFirmwareHint.textContent = !snapshot.firmware.connected
      ? '固件未连接，无法切换档位。'
      : controls.firmware_writable
        ? '写入固件 EC 档位；自定义档位不能从面板写入。'
        : '固件档位当前为只读。';

    renderChoices(
      perfLinuxChoices,
      snapshot.linux_modes,
      snapshot.linux_power.mode,
      snapshot.linux_power.available,
      function (key) { runAction('set_linux_mode', key); }
    );
    perfLinuxHint.textContent = snapshot.linux_power.available
      ? '切换 power-profiles-daemon 的系统电源模式。'
      : 'power-profiles-daemon 不可用。';

    const boost = controls.cpu_boost;
    renderChoices(
      cpuBoostChoices,
      [{ key: '1', label: '开启' }, { key: '0', label: '关闭' }],
      boost.enabled === null || boost.enabled === undefined ? null : String(boost.enabled),
      boost.available,
      function (key) { runAction('set_cpu_boost', Number(key)); }
    );
    cpuBoostHint.textContent = boost.available
      ? (boost.enabled === 1 ? '当前已开启 CPU 加速。' : '当前已关闭 CPU 加速。')
      : 'CPU 加速状态不可用（需要 amd-pstate-epp 调频驱动）。';

    const limit = controls.cpu_limit;
    if (limit.available) {
      cpuLimitHint.textContent = '可调范围 ' + formatKhz(limit.min_khz) + ' – ' + formatKhz(limit.max_khz) +
        ' · ' + limit.policy_count + ' 组调频策略';
      cpuLimitHint.classList.remove('error');
      cpuLimitInput.min = String(limit.min_khz || 0);
      cpuLimitInput.max = String(limit.max_khz || 0);
      cpuLimitInput.placeholder = limit.min_khz + ' – ' + limit.max_khz;
      const currentUnique = uniqueList(limit.current_khz);
      cpuLimitCurrent.textContent = currentUnique.length
        ? '当前上限：' + currentUnique.map(formatKhz).join(' / ')
        : '';
      if (cpuLimitInput.value === '' && document.activeElement !== cpuLimitInput) {
        cpuLimitInput.value = String(limit.current_khz[0] || '');
      }
    } else {
      cpuLimitHint.textContent = limit.error || 'CPU 频率上限不可用。';
      cpuLimitHint.classList.add('error');
      cpuLimitCurrent.textContent = '';
    }
    cpuLimitApply.disabled = busy || !limit.available;
    cpuLimitDefault.disabled = busy || !limit.available;

    const fan = controls.fan_test;
    fanTest8.disabled = busy || !fan.available_8;
    fanTest30.disabled = busy || !fan.available_30;
    fanTestReasons.textContent = fan.reasons && fan.reasons.length ? '当前条件：' + fan.reasons.join(' · ') : '';
    fanTestReasons.hidden = !(fan.reasons && fan.reasons.length);

    perfSensors.replaceChildren();
    snapshot.cards.forEach(function (card) {
      const cell = el('div', 'sensor-cell');
      cell.append(el('span', 'k', card.label));
      const value = card.value === null ? '暂无读数' : card.value + ' ' + card.unit;
      cell.append(el('span', 'v', value));
      if (card.meta) cell.append(el('span', 'm', card.meta));
      perfSensors.appendChild(cell);
    });
    const updated = new Date(snapshot.updated_at_ms);
    perfUpdated.textContent = '更新于 ' + updated.toLocaleTimeString('zh-CN', { hour12: false });
  }

  /* Lighting */
  function renderLighting(data) {
    const controls = data.controls;

    const brightness = controls.brightness;
    brightnessBadge.textContent = brightness.available
      ? (brightness.percent !== null ? brightness.percent + '%' : '未知')
      : '不可用';
    brightnessBadge.className = 'badge' + (brightness.available ? '' : ' off');
    brightnessApply.disabled = busy || !brightness.available;
    brightnessRange.disabled = !brightness.available;
    if (document.activeElement !== brightnessRange) {
      const percent = brightness.percent !== null && brightness.percent !== undefined ? brightness.percent : 50;
      brightnessRange.value = String(Math.min(100, Math.max(10, percent)));
      brightnessValue.textContent = brightnessRange.value + '%';
    }
    brightnessHint.textContent = brightness.available
      ? '背光最大值 ' + brightness.max + ' · 通过 logind 会话设置，无需密码。'
      : '未找到可控的内屏背光。';

    const charge = controls.charge;
    chargeBadge.textContent = charge.text || '未知';
    chargeBadge.className = 'badge' + (charge.available ? '' : ' off');
    chargeApply.disabled = busy || !charge.available;
    chargeSelect.disabled = !charge.available;
    if (document.activeElement !== chargeSelect) {
      const target = charge.threshold !== null && charge.threshold !== undefined
        ? charge.threshold
        : (charge.hint !== null && charge.hint !== undefined ? charge.hint : 0);
      chargeSelect.value = String(target);
    }
    chargeHint.textContent = charge.available
      ? '0 表示不限制充电，50–100 为停止充电的电量百分比。'
      : '固件未连接或限充接口不可写。';

    const keyboard = controls.keyboard;
    kbdBadge.textContent = keyboard.available
      ? (keyboard.level !== null && keyboard.level !== undefined ? keyboard.level + ' 档' : '背光未知')
      : '不可用';
    kbdBadge.className = 'badge' + (keyboard.available ? '' : ' off');
    const levelModes = [0, 1, 2, 3, 4].map(function (level) {
      return { key: String(level), label: String(level) };
    });
    renderChoices(
      kbdLevelChoices,
      levelModes,
      keyboard.level === null || keyboard.level === undefined ? null : String(keyboard.level),
      keyboard.available,
      function (key) { runAction('set_keyboard_level', Number(key)); },
      { compact: true }
    );
    renderChoices(
      kbdEffectChoices,
      keyboard.effects,
      keyboard.effect,
      keyboard.available && keyboard.effect_writable,
      function (key) { runAction('set_keyboard_effect', key); }
    );
    let effectHint = '当前模块未启用灯效控制。';
    if (keyboard.available && keyboard.effect_writable) {
      const found = (keyboard.effects || []).find(function (item) { return item.key === keyboard.effect; });
      effectHint = found ? '当前灯效：' + found.label : '当前灯效未知。';
      if (keyboard.effect !== 'static' && keyboard.level === 0) {
        effectHint += ' 非静态灯效需要先打开键盘背光。';
      }
    }
    kbdEffectHint.textContent = effectHint;

    kbdColorApply.disabled = busy || !keyboard.color_available;
    kbdColorPicker.disabled = !keyboard.color_available;
    kbdColorHex.disabled = !keyboard.color_available;
    if (keyboard.color_available && keyboard.color_hex) {
      if (document.activeElement !== kbdColorHex && document.activeElement !== kbdColorPicker) {
        kbdColorHex.value = keyboard.color_hex;
        kbdColorPicker.value = keyboard.color_hex;
      }
      kbdColorHint.textContent = '当前颜色 ' + keyboard.color_hex + '（固件 0–50 RGB 标度）。';
    } else {
      kbdColorHint.textContent = '固件当前未提供可读取的 RGB 状态。';
    }

    const camera = controls.camera;
    cameraBadge.textContent = camera.power === 1 ? '已开启' : (camera.power === 0 ? '已关闭' : '未知');
    cameraBadge.className = 'badge' + (camera.power === 0 ? ' off' : (camera.writable ? '' : ' off'));
    cameraStatus.textContent = '供电状态：' + (camera.power === 1 ? '开启' : camera.power === 0 ? '关闭' : '未知') +
      ' · ' + camera.status;
    cameraOn.disabled = busy || !camera.writable;
    cameraOff.disabled = busy || !camera.writable;

    const fnLock = controls.fn_lock;
    fnLockBadge.textContent = fnLock.state === 1 ? '固件位开启' : (fnLock.state === 0 ? '固件位关闭' : '不可用');
    fnLockBadge.className = 'badge' + (fnLock.available ? '' : ' off');
    fnLockOn.disabled = busy || !fnLock.available;
    fnLockOff.disabled = busy || !fnLock.available;
  }

  /* GPU */
  async function loadMux(showError) {
    if (gpuMuxLoading) return;
    gpuMuxLoading = true;
    muxRefresh.disabled = true;
    try {
      gpuMux = await apiGet('/api/gpu/mux');
      renderGpuMux();
    } catch (error) {
      if (showError) toast(error.message || '无法读取显卡模式。', 'error');
    } finally {
      gpuMuxLoading = false;
      muxRefresh.disabled = false;
    }
  }

  function renderGpuMux() {
    if (!gpuMux) return;
    muxBadge.textContent = gpuMux.hint === null || gpuMux.hint === undefined ? '无可靠读数' : gpuMux.code_label;
    muxBadge.className = 'badge' + (gpuMux.pending ? ' warn' : '');
    muxReport.textContent = gpuMux.report;
    muxPending.hidden = !gpuMux.pending;
    muxPending.textContent = gpuMux.pending ? '固件保存的模式与当前内屏连接不一致，请重启后再核对。' : '';
    muxHelper.textContent = gpuMux.helper_available
      ? '显卡控制组件已就绪，可预览并保存到固件；重启后生效。'
      : '未安装显卡控制组件，只能通过 BIOS 切换。';
    muxBios.textContent = gpuMux.bios_steps;

    muxModes.replaceChildren();
    (gpuMux.modes || []).forEach(function (mode) {
      const card = el('div', 'mux-mode');
      const title = el('h4', '', mode.label);
      card.appendChild(title);
      const plan = mode.plan;
      if (plan) {
        const currentLabel = plan.current === 0 ? '混合模式' : '独显直连';
        const targetLabel = plan.target === 0 ? '混合模式' : '独显直连';
        card.appendChild(el('div', 'plan', '当前 ' + currentLabel + ' → 目标 ' + targetLabel + ' · 校验 ' + plan.expect.slice(0, 12) + '…'));
        const button = el('button', 'btn primary', '准备保存');
        button.type = 'button';
        button.disabled = busy;
        button.addEventListener('click', function () {
          openMuxModal(mode, plan);
        });
        card.appendChild(button);
      } else {
        card.appendChild(el('div', 'plan error', mode.reason || '当前不可切换。'));
        const button = el('button', 'btn', '不可用');
        button.type = 'button';
        button.disabled = true;
        card.appendChild(button);
      }
      muxModes.appendChild(card);
    });
  }

  function openMuxModal(mode, plan) {
    modalPlan = { mode: mode, plan: plan };
    const currentLabel = plan.current === 0 ? '混合模式' : '独显直连';
    const targetLabel = plan.target === 0 ? '混合模式' : '独显直连';
    muxModalTitle.textContent = '确认切换到' + mode.label;
    muxModalBody.replaceChildren();
    const lines = [
      '将把固件保存的显卡模式从「' + currentLabel + '」改为「' + targetLabel + '」。',
      '此操作只保存设置，不会立即改变当前显示输出；请保存工作后手动重启。',
      '确认时会请求系统授权（pkexec），并校验预览哈希。'
    ];
    lines.forEach(function (text) { muxModalBody.appendChild(el('p', '', text)); });
    const hashLine = el('p', '', '校验值：');
    const hash = el('span', 'mono', plan.expect);
    hashLine.appendChild(hash);
    muxModalBody.appendChild(hashLine);
    muxModal.hidden = false;
    muxModalConfirm.disabled = false;
  }

  function closeMuxModal() {
    modalPlan = null;
    muxModal.hidden = true;
  }

  async function confirmMux() {
    if (!modalPlan || busy) return;
    const mode = modalPlan.mode.key;
    const expect = modalPlan.plan.expect;
    muxModalConfirm.disabled = true;
    setBusy(true);
    try {
      const result = await apiPost('/api/gpu/mux', { mode: mode, expect: expect });
      toast(result.message || (result.ok ? '已保存，下次重启生效。' : '未确认保存成功。'), result.ok ? 'ok' : 'warn');
      closeMuxModal();
      await loadMux(false);
      await poll();
    } catch (error) {
      toast(error.message || '保存失败。', 'error');
      muxModalConfirm.disabled = false;
    } finally {
      setBusy(false);
    }
  }

  async function loadGpuApps(showError) {
    if (gpuAppsLoading) return;
    gpuAppsLoading = true;
    gpuAppsRefresh.disabled = true;
    try {
      gpuApps = await apiGet('/api/gpu/apps');
      if (gpuApps.targets && gpuApps.targets.length) {
        const hasSelected = gpuApps.targets.some(function (target) { return target.gpu === selectedGpu; });
        if (!hasSelected) selectedGpu = gpuApps.targets[0].gpu;
      }
      renderGpuApps();
    } catch (error) {
      if (showError) toast(error.message || '无法读取显卡应用列表。', 'error');
    } finally {
      gpuAppsLoading = false;
      gpuAppsRefresh.disabled = false;
    }
  }

  function renderGpuApps() {
    if (!gpuApps) return;
    gpuAppsMessage.textContent = gpuApps.message
      ? gpuApps.message
      : '已找到 ' + gpuApps.apps.length + ' 个桌面应用，可选显卡：' + gpuApps.targets.map(function (target) { return target.label; }).join('、') + '。';

    const targetModes = (gpuApps.targets || []).map(function (target) {
      return { key: target.gpu, label: target.label };
    });
    renderChoices(
      gpuTargetChoices,
      targetModes,
      selectedGpu,
      gpuApps.available && targetModes.length > 0,
      function (key) {
        selectedGpu = key;
        renderGpuApps();
      }
    );

    const previous = gpuAppSelect.value;
    gpuAppSelect.replaceChildren();
    const placeholder = el('option', '', '选择桌面应用…');
    placeholder.value = '';
    gpuAppSelect.appendChild(placeholder);
    (gpuApps.apps || []).forEach(function (item) {
      const option = el('option', '', item.name);
      option.value = item.id;
      gpuAppSelect.appendChild(option);
    });
    if (previous && (gpuApps.apps || []).some(function (item) { return item.id === previous; })) {
      gpuAppSelect.value = previous;
    }
    const canLaunch = gpuApps.available && gpuApps.targets && gpuApps.targets.length > 0 && !busy;
    gpuLaunchApp.disabled = !canLaunch;
    gpuLaunchCommand.disabled = !canLaunch;
    gpuAppSelect.disabled = !canLaunch;
    gpuCommandInput.disabled = !canLaunch;
  }

  async function launchGpu(payload) {
    if (busy) return;
    setBusy(true);
    try {
      const result = await apiPost('/api/gpu/apps', payload);
      toast(result.message || (result.ok ? '已请求启动应用。' : '未能启动应用。'), result.ok ? 'ok' : 'warn');
      await poll();
    } catch (error) {
      toast(error.message || '启动失败。', 'error');
    } finally {
      setBusy(false);
    }
  }

  async function runGpuCheck() {
    if (gpuCheckLoading || busy) return;
    gpuCheckLoading = true;
    gpuCheckBtn.disabled = true;
    gpuCheckMessage.textContent = '正在检查 OpenGL 与 Vulkan，请稍候…';
    gpuCheckMessage.classList.remove('error');
    try {
      gpuCheckResult = await apiGet('/api/gpu/check');
      gpuCheckMessage.textContent = gpuCheckResult.message;
      renderGpuCheck();
    } catch (error) {
      gpuCheckMessage.textContent = error.message || '检查失败。';
      gpuCheckMessage.classList.add('error');
      toast(error.message || '检查失败。', 'error');
    } finally {
      gpuCheckLoading = false;
      gpuCheckBtn.disabled = false;
    }
  }

  function renderGpuCheck() {
    gpuCheckGrid.replaceChildren();
    if (!gpuCheckResult) return;
    const gpus = [['amd', 'AMD Radeon 780M'], ['nvidia', 'NVIDIA RTX 5060']];
    [['OpenGL', gpuCheckResult.opengl], ['Vulkan', gpuCheckResult.vulkan]].forEach(function (pair) {
      const api = pair[0];
      const results = pair[1] || {};
      gpus.forEach(function (gpuPair) {
        const key = gpuPair[0];
        const value = results[key];
        const cell = el('div', 'check-cell' + (value ? ' ok' : ''));
        cell.append(el('div', 'api', api));
        cell.append(el('div', 'gpu', gpuPair[1]));
        cell.append(el('div', 'result', value || '未通过'));
        gpuCheckGrid.appendChild(cell);
      });
    });
  }

  /* Advanced */
  function renderAdvanced(data) {
    const controls = data.controls;
    const system = data.system;
    const moduleState = controls.module;

    moduleBadge.textContent = moduleState.loaded ? '已连接' : (moduleState.driver_available ? '未连接' : '未找到驱动');
    moduleBadge.className = 'badge' + (moduleState.loaded ? '' : ' warn');
    moduleStatus.textContent = '驱动版本 ' + (moduleState.version || '未知') +
      ' · ' + (moduleState.loaded ? '模块已加载' : (moduleState.driver_available ? '模块可用但未加载' : '未找到 jiaolong_ro 模块')) +
      ' · 参数 ' + (moduleState.parameters || []).length + ' 项';
    moduleParams.replaceChildren();
    (moduleState.parameters || []).forEach(function (item) {
      const chip = el('span', 'param');
      const name = el('b', '', item.name);
      chip.append(name, document.createTextNode(' = ' + item.value));
      moduleParams.appendChild(chip);
    });
    moduleToggle.textContent = moduleState.loaded ? '断开固件' : '连接固件';
    moduleToggle.disabled = busy || (!moduleState.loaded && !moduleState.driver_available);

    diagnostics.replaceChildren();
    function diag(label, value) {
      const item = el('div', 'diag-item');
      item.append(el('span', 'k', label), el('span', 'v', value === null || value === undefined || value === '' ? '—' : String(value)));
      diagnostics.appendChild(item);
    }
    diag('厂商', system.vendor);
    diag('型号', system.product);
    diag('系列', system.family);
    diag('主板', system.board);
    diag('BIOS', system.bios);
    diag('EC 固件', system.ec);
    diag('内核', system.kernel);
    diag('处理器', system.cpu_model);
    diag('内存', system.memory || '—');
    diag('外接电源', system.ac_online === true ? '已连接' : (system.ac_online === false ? '未连接' : '—'));
    const battery = system.battery;
    let batteryText = '未检测到电池';
    if (battery.present) {
      const parts = [];
      if (battery.capacity !== null && battery.capacity !== undefined) parts.push(battery.capacity + '%');
      parts.push(battery.status_label);
      if (battery.power_w !== null && battery.power_w !== undefined) parts.push(battery.power_w.toFixed(1) + ' W');
      if (battery.health_percent !== null && battery.health_percent !== undefined) parts.push('健康 ' + battery.health_percent.toFixed(0) + '%');
      batteryText = parts.join(' · ');
    }
    diag('电池', batteryText);
    diag('内屏连接', system.displays.length ? system.displays.join('、') : '未检测到');
    diag('刷新率模式', system.display_modes.length ? system.display_modes.join('；') : '—');
    const boardLabels = ['EC CPU', 'EC GPU'];
    const temps = (system.board_temps || []).map(function (value, index) {
      const label = boardLabels[index] || ('温度 ' + (index + 1));
      return value === null || value === undefined ? label + ' —' : label + ' ' + value.toFixed(0) + ' °C';
    });
    diag('板载温度', temps.join(' · '));

    oemEvent.textContent = system.oem_event || '未启用监听';
    oemRegisters.textContent = system.oem_registers || '当前模块未提供';
    coolingRegisters.textContent = system.cooling_registers || '当前模块未提供';

    if (!extrasDraft) {
      extrasDraft = {
        rules: Object.assign({}, data.extras.rules || {}),
        login_brightness: data.extras.login_brightness === undefined ? null : data.extras.login_brightness,
        dirty: false
      };
    } else if (!extrasDraft.dirty) {
      extrasDraft.rules = Object.assign({}, data.extras.rules || {});
      extrasDraft.login_brightness = data.extras.login_brightness === undefined ? null : data.extras.login_brightness;
    }
    extrasPath.textContent = '配置文件：' + data.extras.config_path +
      (data.extras.x11 ? ' · Cinnamon X11 会话' : ' · 当前不是 Cinnamon X11 会话，应用联动不可用');
    renderExtrasDraft();
    renderExtrasWindows();
    extrasSave.disabled = busy;
    extrasReset.disabled = busy;
    extrasAddRule.disabled = busy;
    if (document.activeElement !== extrasLoginBrightness) {
      extrasLoginBrightness.value = extrasDraft.login_brightness === null || extrasDraft.login_brightness === undefined
        ? ''
        : String(extrasDraft.login_brightness);
    }

    const voice = data.voice;
    voiceBadge.textContent = voice.ready ? (voice.active ? '已启用' : '未启用') : '不可用';
    voiceBadge.className = 'badge' + (voice.ready && voice.active ? '' : ' off');
    voiceStatus.textContent = voice.ready
      ? '服务 ' + voice.unit + ' · 输出 ' + voice.sink + ' · ' + (voice.active ? '正在运行' : '当前未运行')
      : '人声均衡组件未安装或配置文件缺失。';
    voiceToggle.textContent = voice.active ? '关闭人声均衡' : '启用人声均衡';
    voiceToggle.disabled = busy || !voice.ready;
  }

  function renderExtrasDraft() {
    if (!extrasDraft) return;
    const signature = JSON.stringify([busy, extrasDraft.rules, extrasDraft.login_brightness]);
    if (signature === extrasDraftSig) return;
    extrasDraftSig = signature;

    extrasRules.replaceChildren();
    const entries = Object.keys(extrasDraft.rules).sort();
    if (entries.length === 0) {
      extrasRules.appendChild(el('div', 'empty-note', '尚未添加规则。可手动输入窗口类别，或从右侧当前窗口添加。'));
    }
    entries.forEach(function (name) {
      const row = el('div', 'rule-row');
      row.appendChild(el('span', 'name mono', name));
      const select = el('select', 'input');
      [['power-saver', '节能'], ['performance', '性能']].forEach(function (pair) {
        const option = el('option', '', pair[1]);
        option.value = pair[0];
        select.appendChild(option);
      });
      select.value = extrasDraft.rules[name];
      select.addEventListener('change', function () {
        extrasDraft.rules[name] = select.value;
        extrasDraft.dirty = true;
        extrasDraftSig = '';
      });
      const remove = el('button', 'btn small', '删除');
      remove.type = 'button';
      remove.addEventListener('click', function () {
        delete extrasDraft.rules[name];
        extrasDraft.dirty = true;
        extrasDraftSig = '';
        renderExtrasDraft();
      });
      row.append(select, remove);
      extrasRules.appendChild(row);
    });
  }

  function renderExtrasWindows() {
    extrasWindows.replaceChildren();
    if (!extrasWindowData) {
      extrasWindowsMessage.textContent = '点击「读取当前窗口」获取可添加的窗口类别。';
      return;
    }
    extrasWindowsMessage.textContent = extrasWindowData.message || '';
    if (!extrasWindowData.available) {
      extrasWindows.appendChild(el('div', 'empty-note', extrasWindowData.message || '当前不是 Cinnamon X11 会话。'));
      return;
    }
    if (!extrasWindowData.windows || extrasWindowData.windows.length === 0) {
      extrasWindows.appendChild(el('div', 'empty-note', extrasWindowData.message || '当前没有可读取的窗口。'));
      return;
    }
    extrasWindowData.windows.forEach(function (windowInfo) {
      const row = el('div', 'window-row');
      row.appendChild(el('span', 'class', windowInfo.class || '（无类别）'));
      row.appendChild(el('span', 'title', windowInfo.title || ''));
      const add = el('button', 'btn small', extrasDraft && extrasDraft.rules[windowInfo.class] ? '已添加' : '添加');
      add.type = 'button';
      add.disabled = !windowInfo.class || (extrasDraft && !!extrasDraft.rules[windowInfo.class]);
      add.addEventListener('click', function () {
        if (!extrasDraft || !windowInfo.class) return;
        extrasDraft.rules[windowInfo.class] = extrasModeSelect.value;
        extrasDraft.dirty = true;
        extrasDraftSig = '';
        renderExtrasDraft();
        renderExtrasWindows();
      });
      row.appendChild(add);
      extrasWindows.appendChild(row);
    });
  }

  async function loadExtrasWindows(showError) {
    if (extrasWindowsLoading) return;
    extrasWindowsLoading = true;
    extrasWindowsRefresh.disabled = true;
    try {
      extrasWindowData = await apiGet('/api/extras/windows');
      renderExtrasWindows();
    } catch (error) {
      extrasWindowsMessage.textContent = error.message || '读取窗口失败。';
      if (showError) toast(error.message || '读取窗口失败。', 'error');
    } finally {
      extrasWindowsLoading = false;
      extrasWindowsRefresh.disabled = false;
    }
  }

  function buildCinnamonButtons() {
    cinnamonButtons.replaceChildren();
    CINNAMON_PANELS.forEach(function (pair) {
      const button = el('button', 'choice', pair[1]);
      button.type = 'button';
      button.addEventListener('click', function () {
        if (button.disabled) return;
        runAction('open_settings', pair[0]);
      });
      cinnamonButtons.appendChild(button);
    });
  }

  /* Render dispatch */
  function renderAll() {
    if (!state) return;
    renderOverview(state);
    renderPerformance(state);
    renderLighting(state);
    renderAdvanced(state);
    if (gpuMux) renderGpuMux();
    if (gpuApps) renderGpuApps();
    renderExtrasWindows();
    Array.from(cinnamonButtons.querySelectorAll('button')).forEach(function (button) {
      button.disabled = busy;
    });
  }

  /* Routing */
  function showPage(page) {
    if (!PAGE_META[page]) page = 'overview';
    currentPage = page;
    pages.forEach(function (section) {
      section.hidden = section.dataset.page !== page;
    });
    navItems.forEach(function (item) {
      const on = item.dataset.page === page;
      item.classList.toggle('on', on);
      if (on) item.setAttribute('aria-current', 'page');
      else item.removeAttribute('aria-current');
    });
    pageTitle.textContent = PAGE_META[page].title;
    pageSubtitle.textContent = PAGE_META[page].subtitle;
    main.scrollTop = 0;
    if (page === 'gpu') {
      if (!gpuMux) loadMux(true);
      if (!gpuApps) loadGpuApps(true);
    }
    if (page === 'advanced' && !extrasWindowData) {
      loadExtrasWindows(false);
    }
  }

  window.addEventListener('hashchange', function () {
    showPage(window.location.hash.replace(/^#/, '') || 'overview');
  });

  /* Polling */
  function schedule() {
    clearTimeout(pollTimer);
    pollTimer = setTimeout(poll, POLL_MS);
  }

  async function poll() {
    if (polling) return;
    polling = true;
    try {
      const data = await apiGet('/api/state');
      state = data;
      renderAll();
    } catch (error) {
      app.dataset.state = 'offline';
      statusText.textContent = '连接中断';
      footnote.textContent = '无法连接本地服务，正在重试…';
      footnote.classList.add('warn');
    } finally {
      polling = false;
      schedule();
    }
  }

  /* Event wiring */
  brightnessRange.addEventListener('input', function () {
    brightnessValue.textContent = brightnessRange.value + '%';
  });
  brightnessApply.addEventListener('click', function () {
    runAction('set_brightness', Number(brightnessRange.value));
  });
  chargeApply.addEventListener('click', function () {
    runAction('set_charge_threshold', Number(chargeSelect.value));
  });
  kbdColorPicker.addEventListener('input', function () {
    kbdColorHex.value = kbdColorPicker.value.toUpperCase();
  });
  kbdColorHex.addEventListener('input', function () {
    const value = kbdColorHex.value.trim();
    if (/^#[0-9a-fA-F]{6}$/.test(value)) kbdColorPicker.value = value;
  });
  kbdColorApply.addEventListener('click', function () {
    const value = kbdColorHex.value.trim();
    if (!/^#[0-9a-fA-F]{6}$/.test(value)) {
      toast('请使用 #RRGGBB 格式。', 'error');
      return;
    }
    const rgb = [1, 3, 5].map(function (start) {
      return pyRound(parseInt(value.slice(start, start + 2), 16) * 50 / 255);
    });
    if (rgb.every(function (channel) { return channel === 0; })) {
      toast('关灯请使用背光 0 档。', 'error');
      return;
    }
    runAction('set_keyboard_color', rgb);
  });
  cameraOn.addEventListener('click', function () { runAction('set_camera_power', 1); });
  cameraOff.addEventListener('click', function () { runAction('set_camera_power', 0); });
  fnLockOn.addEventListener('click', function () { runAction('set_fn_lock', 1); });
  fnLockOff.addEventListener('click', function () { runAction('set_fn_lock', 0); });

  cpuLimitApply.addEventListener('click', function () {
    const value = cpuLimitInput.value.trim();
    if (!/^[0-9]{1,8}$/.test(value)) {
      toast('请输入 kHz 上限，或用恢复默认按钮。', 'error');
      return;
    }
    runAction('set_cpu_limit', value);
  });
  cpuLimitDefault.addEventListener('click', function () {
    cpuLimitInput.value = '';
    runAction('set_cpu_limit', 'default');
  });
  fanTest8.addEventListener('click', function () { runAction('run_fan_test', 8); });
  fanTest30.addEventListener('click', function () { runAction('run_fan_test', 30); });

  muxRefresh.addEventListener('click', function () { loadMux(true); });
  muxModalCancel.addEventListener('click', closeMuxModal);
  muxModalConfirm.addEventListener('click', confirmMux);
  muxModal.addEventListener('click', function (event) {
    if (event.target === muxModal) closeMuxModal();
  });
  window.addEventListener('keydown', function (event) {
    if (event.key === 'Escape' && !muxModal.hidden) closeMuxModal();
  });

  gpuAppsRefresh.addEventListener('click', function () { loadGpuApps(true); });
  gpuLaunchApp.addEventListener('click', function () {
    const appId = gpuAppSelect.value;
    if (!appId) {
      toast('请选择应用或输入程序名。', 'warn');
      return;
    }
    launchGpu({ gpu: selectedGpu, app_id: appId });
  });
  gpuLaunchCommand.addEventListener('click', function () {
    const command = gpuCommandInput.value.trim();
    if (!command) {
      toast('请选择应用或输入程序名。', 'warn');
      return;
    }
    launchGpu({ gpu: selectedGpu, command: command });
  });
  gpuCheckBtn.addEventListener('click', runGpuCheck);

  moduleToggle.addEventListener('click', function () {
    runAction('toggle_firmware', null);
  });
  diagRefresh.addEventListener('click', function () { poll(); });

  extrasAddRule.addEventListener('click', function () {
    if (!extrasDraft) return;
    const raw = extrasClassInput.value.trim();
    if (!raw) {
      toast('请输入窗口类别。', 'warn');
      return;
    }
    if (raw.length > 128) {
      toast('窗口类别过长。', 'warn');
      return;
    }
    extrasDraft.rules[raw.toLowerCase()] = extrasModeSelect.value;
    extrasDraft.dirty = true;
    extrasDraftSig = '';
    extrasClassInput.value = '';
    renderExtrasDraft();
    renderExtrasWindows();
  });
  extrasLoginBrightness.addEventListener('change', function () {
    if (!extrasDraft) return;
    extrasDraft.login_brightness = extrasLoginBrightness.value === '' ? null : Number(extrasLoginBrightness.value);
    extrasDraft.dirty = true;
    extrasDraftSig = '';
  });
  extrasReset.addEventListener('click', function () {
    if (!state) return;
    extrasDraft = {
      rules: Object.assign({}, state.extras.rules || {}),
      login_brightness: state.extras.login_brightness === undefined ? null : state.extras.login_brightness,
      dirty: false
    };
    extrasDraftSig = '';
    renderExtrasDraft();
    renderExtrasWindows();
    if (state) {
      extrasLoginBrightness.value = extrasDraft.login_brightness === null || extrasDraft.login_brightness === undefined
        ? ''
        : String(extrasDraft.login_brightness);
    }
  });
  extrasSave.addEventListener('click', async function () {
    if (!extrasDraft || busy) return;
    const payload = {
      rules: Object.assign({}, extrasDraft.rules),
      login_brightness: extrasLoginBrightness.value === '' ? null : Number(extrasLoginBrightness.value)
    };
    const result = await runAction('save_extras', payload);
    if (result && result.ok) {
      extrasDraft.dirty = false;
      extrasDraftSig = '';
      renderExtrasDraft();
    }
  });
  extrasWindowsRefresh.addEventListener('click', function () { loadExtrasWindows(true); });

  voiceToggle.addEventListener('click', function () {
    if (!state) return;
    runAction('set_voice_filter', !state.voice.active);
  });

  window.addEventListener('pagehide', function () {
    const url = '/api/bye?token=' + encodeURIComponent(TOKEN);
    if (navigator.sendBeacon) navigator.sendBeacon(url);
    else if (navigator.fetch) navigator.fetch(url, { method: 'POST', keepalive: true }).catch(function () {});
  });

  /* Init */
  (function buildChargeOptions() {
    const zero = el('option', '', '0 · 不限制');
    zero.value = '0';
    chargeSelect.appendChild(zero);
    for (let value = 50; value <= 100; value += 5) {
      const option = el('option', '', value + '%');
      option.value = String(value);
      chargeSelect.appendChild(option);
    }
  })();
  buildCinnamonButtons();

  const initialPage = window.location.hash.replace(/^#/, '') || 'overview';
  showPage(initialPage);
  poll();
})();
