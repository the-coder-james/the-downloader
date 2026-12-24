// The Downloader: media detector.
//
// Injected at document start into every frame of the built-in browser. It
// never changes what the page loads. It only watches for media:
//   * network requests (fetch, XHR, Resource Timing) for manifests (.m3u8,
//     .mpd) and media files, by extension or Content-Type;
//   * <video>/<audio> elements and their real (non-blob) sources;
//   * MediaSource-backed "blob:" videos, which are fed from those manifests;
//   * EME (DRM) use, so the app can warn that a video may be protected.
// When the user asks the app to save a video the page holds as one whole
// Blob, the frame that made it sends the bytes (see pullBlob below and
// src-tauri/src/blobsave.rs, which checks everything it receives).
// It also draws a "Download this video" button over videos the pointer is on,
// and Alt+Shift+D picks the largest visible video from the keyboard.
//
// Subframes post what they find to the top frame, which forwards it to the
// app. The token only filters out unrelated messages: it is not a security
// boundary. The app validates every report.
(function () {
  'use strict';
  if (window.__tdlInstalled) return;
  try {
    Object.defineProperty(window, '__tdlInstalled', { value: true });
  } catch (_) {
    return;
  }
  if (!/^https?:$/.test(location.protocol)) return;

  var TOKEN = '__TDL_TOKEN__';
  var isTop = window === window.top;
  var MEDIA_EXT = /\.(m3u8|mpd|mp4|webm|mov|m4v|mkv|flv|ogv|m4a|mp3|ogg|opus|wav|flac)(?:[?#]|$)/i;
  var ISM = /\.isml?\/manifest/i;
  var MEDIA_MIME = /(mpegurl|dash\+xml|^video\/|^audio\/)/i;
  var SEGMENT_EXT = /\.(ts|m4s|m4f|cmfv|cmfa|vtt|key|aac)(?:[?#]|$)/i;
  var SEGMENT_MIME = /(mp2t|iso\.segment|audio\/aac)/i;
  var RANGE_PARAM = /[?&](range|bytestart|byterange)=/i;
  var MAX_REPORTS = 250;

  var seen = new Set();
  var recent = [];
  var reports = 0;
  var overlayEnabled = true;

  function invoke(cmd, args) {
    var t = window.__TAURI_INTERNALS__;
    if (!t || typeof t.invoke !== 'function') return Promise.reject(new Error('no ipc'));
    return t.invoke(cmd, args);
  }

  function send(msg) {
    msg.frameUrl = location.href;
    if (isTop) {
      invoke('report_media', { report: msg }).catch(function () {});
    } else {
      try {
        window.top.postMessage({ __tdl: TOKEN, msg: msg }, '*');
      } catch (_) {}
    }
  }

  if (isTop) {
    // Registered before any page script, so our messages can be hidden from
    // the page's own listeners.
    window.addEventListener(
      'message',
      function (e) {
        var d = e.data;
        if (!d || d.__tdl !== TOKEN || typeof d.msg !== 'object') return;
        e.stopImmediatePropagation();
        invoke('report_media', { report: d.msg }).catch(function () {});
      },
      true
    );
  }

  function absolute(u) {
    try {
      return new URL(u, location.href).href;
    } catch (_) {
      return null;
    }
  }

  function consider(rawUrl, mime, kind) {
    if (!rawUrl || reports >= MAX_REPORTS) return;
    var url = absolute(String(rawUrl));
    if (!url || !/^https?:/i.test(url)) return;
    if (SEGMENT_EXT.test(url) || RANGE_PARAM.test(url)) return;
    if (mime && SEGMENT_MIME.test(mime)) return;
    var byExt = MEDIA_EXT.test(url) || ISM.test(url);
    var byMime = !!mime && MEDIA_MIME.test(mime);
    if (!byExt && !byMime) return;
    if (seen.has(url)) return;
    seen.add(url);
    reports++;
    recent.push(url);
    if (recent.length > 40) recent.shift();
    send({ kind: kind || 'stream', url: url, mime: mime || null, title: document.title || null });
  }

  // ---- network: fetch ----
  var nativeFetch = window.fetch;
  if (typeof nativeFetch === 'function') {
    var wrappedFetch = function fetch(input) {
      var p = nativeFetch.apply(this, arguments);
      try {
        var u = typeof input === 'string' ? input : input && input.url ? input.url : String(input);
        consider(u, null);
        p.then(
          function (r) {
            try {
              var ct = r.headers.get('content-type');
              if (ct) consider(r.url || u, ct);
            } catch (_) {}
          },
          function () {}
        );
      } catch (_) {}
      return p;
    };
    try {
      Object.defineProperty(wrappedFetch, 'toString', {
        value: function () {
          return nativeFetch.toString();
        }
      });
    } catch (_) {}
    window.fetch = wrappedFetch;
  }

  // ---- network: XMLHttpRequest ----
  var xhrProto = window.XMLHttpRequest && window.XMLHttpRequest.prototype;
  if (xhrProto && xhrProto.open) {
    var nativeOpen = xhrProto.open;
    xhrProto.open = function (method, url) {
      try {
        var u = String(url);
        consider(u, null);
        this.addEventListener(
          'load',
          function () {
            try {
              var ct = this.getResponseHeader('content-type');
              if (ct) consider(this.responseURL || u, ct);
            } catch (_) {}
          },
          { once: true }
        );
      } catch (_) {}
      return nativeOpen.apply(this, arguments);
    };
  }

  // ---- network: everything else the page loads (incl. <video src>) ----
  try {
    new PerformanceObserver(function (list) {
      list.getEntries().forEach(function (e) {
        consider(e.name, null);
      });
    }).observe({ type: 'resource', buffered: true });
  } catch (_) {}

  // ---- blob: and MediaSource ----
  var blobKinds = new Map();
  // Weak, so a Blob the page lets go of can still be freed.
  var blobRefs = new Map();
  var nativeCreateObjectURL = URL.createObjectURL;
  URL.createObjectURL = function (obj) {
    var u = nativeCreateObjectURL.apply(this, arguments);
    try {
      if (typeof MediaSource !== 'undefined' && obj instanceof MediaSource) blobKinds.set(u, 'mse');
      else if (obj instanceof Blob && /^(video|audio)\//.test(obj.type)) {
        blobKinds.set(u, 'blob');
        if (typeof WeakRef === 'function') blobRefs.set(u, new WeakRef(obj));
      }
    } catch (_) {}
    return u;
  };

  // ---- saving a whole-file blob, when the user asked the app to ----
  var CHUNK = 4 * 1024 * 1024;
  function pullBlob(token, url) {
    if (typeof token !== 'string' || blobKinds.get(url) !== 'blob') return; // not made in this frame
    var t = window.__TAURI_INTERNALS__;
    if (!t || typeof t.invoke !== 'function') return;
    var ref = blobRefs.get(url);
    var held = ref ? ref.deref() : null;
    // The page may have revoked the URL; the Blob itself still works.
    var get = held
      ? Promise.resolve(held)
      : fetch(url).then(function (r) {
          return r.blob();
        });
    get
      .then(function (blob) {
        var size = blob.size;
        var off = 0;
        function next() {
          if (off >= size) return invoke('blob_done', { token: token, size: size, error: null });
          var end = Math.min(off + CHUNK, size);
          return blob
            .slice(off, end)
            .arrayBuffer()
            .then(function (buf) {
              var headers = { 'Tdl-Token': token, 'Tdl-Offset': String(off) };
              if (off === 0) headers['Tdl-Total'] = String(size);
              return t.invoke('blob_chunk', buf, { headers: headers });
            })
            .then(function () {
              off = end;
              return next();
            });
        }
        return next();
      })
      .catch(function (e) {
        var why = String((e && e.message) || e).slice(0, 200);
        invoke('blob_done', { token: token, size: 0, error: why }).catch(function () {});
      });
  }
  // Passes the request to the frames that could have made the blob. A blob:
  // URL carries its creator's origin, and postMessage with that targetOrigin
  // is only delivered to frames of that origin, so other frames on the page
  // (ads, widgets) never see the token. The whole frame tree is walked from
  // the top: frames/length are readable across origins.
  function relayPull(data) {
    var origin;
    try {
      origin = new URL(String(data.url).slice(5)).origin;
    } catch (_) {
      return;
    }
    if (!/^https?:\/\//.test(origin)) return;
    (function walk(w, depth) {
      if (depth > 8) return;
      for (var i = 0; i < w.frames.length; i++) {
        var f = null;
        try {
          f = w.frames[i];
          f.postMessage({ __tdl: TOKEN, pull: data }, origin);
        } catch (_) {}
        if (f) {
          try {
            walk(f, depth + 1);
          } catch (_) {}
        }
      }
    })(window, 0);
  }
  if (isTop) {
    // The app calls this (webview.eval) after the user chose "Save".
    Object.defineProperty(window, '__tdlPull', {
      value: function (token, url) {
        pullBlob(token, url);
        relayPull({ token: token, url: url });
      }
    });
  } else {
    window.addEventListener(
      'message',
      function (e) {
        var d = e.data;
        if (!d || d.__tdl !== TOKEN || !d.pull || e.source !== window.top) return;
        e.stopImmediatePropagation();
        pullBlob(d.pull.token, d.pull.url);
      },
      true
    );
  }

  // ---- DRM (EME): only noted, never touched ----
  if (navigator.requestMediaKeySystemAccess) {
    var nativeRmksa = navigator.requestMediaKeySystemAccess;
    var drmReported = false;
    navigator.requestMediaKeySystemAccess = function (keySystem) {
      if (!drmReported) {
        drmReported = true;
        send({ kind: 'drm', url: null, mime: String(keySystem).slice(0, 100), title: document.title || null });
      }
      return nativeRmksa.apply(navigator, arguments);
    };
  }

  // ---- media elements ----
  function considerElement(el) {
    var src = el.currentSrc || el.src;
    if (src && !/^(blob|data|mediastream):/i.test(src)) {
      consider(src, el.tagName === 'AUDIO' ? 'audio/element' : 'video/element', 'element');
    }
    var sources = el.querySelectorAll('source');
    for (var i = 0; i < sources.length; i++) {
      if (sources[i].src) consider(sources[i].src, sources[i].type || null, 'element');
    }
  }
  ['loadstart', 'loadedmetadata', 'play'].forEach(function (type) {
    document.addEventListener(
      type,
      function (e) {
        var t = e.target;
        if (t instanceof HTMLMediaElement) considerElement(t);
      },
      true
    );
  });

  // ---- the "Download this video" button ----
  var host = null;
  var btn = null;
  var current = null;
  var hideTimer = 0;
  var lastMove = 0;

  function css(el, props) {
    for (var k in props) el.style.setProperty(k, props[k], 'important');
  }

  function ensureButton() {
    if (btn) return btn;
    // Styles go through the CSSOM so a strict page CSP cannot block them.
    host = document.createElement('tdl-overlay');
    css(host, { all: 'initial', position: 'fixed', top: '0', left: '0', width: '0', height: '0', 'z-index': '2147483647' });
    var root = host.attachShadow({ mode: 'closed' });
    btn = document.createElement('button');
    btn.type = 'button';
    btn.title = 'Send this video to The Downloader (Alt+Shift+D)';
    btn.textContent = '\u2B07  Download this video';
    css(btn, {
      all: 'initial',
      position: 'fixed',
      display: 'none',
      cursor: 'pointer',
      'font-family': '-apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, sans-serif',
      'font-size': '13px',
      'font-weight': '600',
      'line-height': '1',
      color: '#ffffff',
      background: '#6d28d9',
      padding: '8px 12px',
      'border-radius': '8px',
      'box-shadow': '0 2px 10px rgba(0,0,0,.4)',
      'white-space': 'nowrap',
      'z-index': '2147483647'
    });
    btn.addEventListener('mouseenter', function () {
      clearTimeout(hideTimer);
      css(btn, { background: '#5b21b6' });
    });
    btn.addEventListener('mouseleave', function () {
      css(btn, { background: '#6d28d9' });
      scheduleHide();
    });
    btn.addEventListener(
      'click',
      function (e) {
        e.preventDefault();
        e.stopPropagation();
        if (current) pick(current);
      },
      true
    );
    root.appendChild(btn);
    (document.documentElement || document.body).appendChild(host);
    return btn;
  }

  /** Videos in the document plus those inside open shadow roots on `path`. */
  function videoCandidates(path) {
    var list = Array.prototype.slice.call(document.getElementsByTagName('video'));
    if (path) {
      for (var i = 0; i < path.length; i++) {
        var el = path[i];
        if (el instanceof HTMLVideoElement && list.indexOf(el) < 0) list.push(el);
        if (el && el.shadowRoot) {
          var inner = el.shadowRoot.querySelectorAll('video');
          for (var j = 0; j < inner.length; j++) if (list.indexOf(inner[j]) < 0) list.push(inner[j]);
        }
      }
    }
    return list;
  }

  /** Every video, including in open shadow roots (used on key press only). */
  function allVideos() {
    var list = Array.prototype.slice.call(document.getElementsByTagName('video'));
    var all = document.querySelectorAll('*');
    for (var i = 0; i < all.length; i++) {
      if (all[i].shadowRoot) {
        var inner = all[i].shadowRoot.querySelectorAll('video');
        for (var j = 0; j < inner.length; j++) list.push(inner[j]);
      }
    }
    return list;
  }

  function videoAt(x, y, path) {
    var vids = videoCandidates(path);
    var best = null;
    var bestArea = 0;
    for (var i = 0; i < vids.length; i++) {
      var r = vids[i].getBoundingClientRect();
      if (r.width < 120 || r.height < 70) continue;
      if (x < r.left || x > r.right || y < r.top || y > r.bottom) continue;
      var area = r.width * r.height;
      if (area > bestArea) {
        best = vids[i];
        bestArea = area;
      }
    }
    return best;
  }

  function show(v) {
    var b = ensureButton();
    if (!host.isConnected) (document.documentElement || document.body).appendChild(host);
    current = v;
    clearTimeout(hideTimer);
    var r = v.getBoundingClientRect();
    css(b, { display: 'block' });
    var w = b.offsetWidth || 180;
    css(b, {
      top: Math.max(6, r.top + 10) + 'px',
      left: Math.max(6, Math.min(window.innerWidth - w - 6, r.right - w - 10)) + 'px'
    });
    scheduleHide(2500);
  }

  function scheduleHide(ms) {
    clearTimeout(hideTimer);
    hideTimer = setTimeout(function () {
      if (btn) css(btn, { display: 'none' });
    }, ms || 600);
  }

  document.addEventListener(
    'mousemove',
    function (e) {
      if (!overlayEnabled) return;
      var now = Date.now();
      if (now - lastMove < 100) return;
      lastMove = now;
      var v = videoAt(e.clientX, e.clientY, e.composedPath ? e.composedPath() : null);
      if (v) show(v);
    },
    { capture: true, passive: true }
  );
  window.addEventListener(
    'scroll',
    function () {
      if (btn) css(btn, { display: 'none' });
    },
    { capture: true, passive: true }
  );

  function pick(v) {
    var src = v.currentSrc || v.src || '';
    var isBlob = /^blob:/i.test(src);
    considerElement(v);
    send({
      kind: 'picked',
      url: isBlob || !src ? null : absolute(src),
      isBlob: isBlob,
      mime: isBlob ? blobKinds.get(src) || null : null,
      blobUrl: isBlob && blobKinds.get(src) === 'blob' ? src : null,
      title: document.title || null,
      candidates: recent.slice(-30),
      width: v.videoWidth || null,
      height: v.videoHeight || null,
      duration: isFinite(v.duration) ? v.duration : null
    });
    if (btn) {
      btn.textContent = '\u2713  Sent to The Downloader';
      setTimeout(function () {
        if (btn) btn.textContent = '\u2B07  Download this video';
      }, 1800);
    }
  }

  // ---- keyboard: Alt+Shift+D picks the largest visible video ----
  function largestVisibleVideo() {
    var vids = allVideos();
    var best = null;
    var bestScore = 0;
    for (var i = 0; i < vids.length; i++) {
      var r = vids[i].getBoundingClientRect();
      var w = Math.min(r.right, window.innerWidth) - Math.max(r.left, 0);
      var h = Math.min(r.bottom, window.innerHeight) - Math.max(r.top, 0);
      if (w < 80 || h < 45) continue;
      // A playing video wins over a bigger paused one.
      var score = w * h * (vids[i].paused ? 1 : 4);
      if (score > bestScore) {
        best = vids[i];
        bestScore = score;
      }
    }
    return best;
  }

  document.addEventListener(
    'keydown',
    function (e) {
      if (!e.altKey || !e.shiftKey || e.ctrlKey || e.metaKey || e.code !== 'KeyD') return;
      var v = largestVisibleVideo();
      if (v) {
        e.preventDefault();
        e.stopPropagation();
        pick(v);
      } else if (isTop) {
        // The video may be in an iframe this frame can't see into: let the
        // app offer everything found on the page.
        e.preventDefault();
        send({ kind: 'picked', url: null, isBlob: false, title: document.title || null, candidates: recent.slice(-30) });
      }
    },
    true
  );

  // ---- cosmetic filtering (top frame only) ----
  var cosmeticSheet = null;
  var cosmeticStyle = null;

  /** Sets the element-hiding CSS, replacing what an earlier page set. */
  function setCss(text) {
    try {
      if (!cosmeticSheet) {
        cosmeticSheet = new CSSStyleSheet();
        document.adoptedStyleSheets = document.adoptedStyleSheets.concat([cosmeticSheet]);
      }
      cosmeticSheet.replaceSync(text || '');
      return;
    } catch (_) {}
    try {
      if (!cosmeticStyle) {
        cosmeticStyle = document.createElement('style');
        (document.head || document.documentElement).appendChild(cosmeticStyle);
      }
      cosmeticStyle.textContent = text || '';
    } catch (_) {}
  }

  function loadPageConfig() {
    invoke('page_config', {})
      .then(function (cfg) {
        if (!cfg) return;
        overlayEnabled = cfg.overlay !== false;
        setCss(cfg.css);
      })
      .catch(function () {});
  }

  if (isTop) {
    loadPageConfig();

    // Single-page apps change the URL without loading a page. Tell the app,
    // so the tab and "found media" follow, and refresh the cosmetic CSS.
    var lastHref = location.href;
    var checkUrl = function () {
      if (location.href === lastHref) return;
      lastHref = location.href;
      send({ kind: 'navigated', url: location.href, title: document.title || null });
      loadPageConfig();
    };
    ['pushState', 'replaceState'].forEach(function (name) {
      var original = history[name];
      if (typeof original !== 'function') return;
      history[name] = function () {
        var result = original.apply(this, arguments);
        setTimeout(checkUrl, 0);
        return result;
      };
    });
    window.addEventListener('popstate', checkUrl);
  }
})();
