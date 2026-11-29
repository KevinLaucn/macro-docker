/**
 * Windows 7 SP1 x64 / WebView2 109 (Chromium 109) Runtime Compatibility Layer.
 *
 * Executed before any module in the official `apps/web` bundle (and injected into
 * Web Workers for JS intrinsics):
 * 1. Polyfills ES2023/ES2024 & DOM APIs added in Chrome 110–126 (toSorted, toReversed,
 *    toSpliced, Array/TypedArray.prototype.with, Object.groupBy, Map.groupBy,
 *    Promise.withResolvers, URL.canParse, AbortSignal.any, Array.fromAsync, Set methods,
 *    Popover API stubs).
 * 2. Resolves Tailwind v4 / modern CSS `oklch()`, `oklab()`, relative color syntax,
 *    and `color-mix()` rules + custom properties into standard `rgba()` on Chromium 109.
 * 3. Bridges `plugin:opener|open_url` desktop OAuth / Gmail link callbacks (`macro://...`)
 *    through the isolated Win7 local loopback listener so `macro://` is never hijacked
 *    from a co-installed Windows 10+ Macro client.
 */
(function installWin7WebView109Compat() {
  "use strict";

  var g = typeof globalThis !== "undefined" ? globalThis : typeof self !== "undefined" ? self : window;
  if (g.__MACRO_WIN7_COMPAT_INSTALLED__) return;
  Object.defineProperty(g, "__MACRO_WIN7_COMPAT_INSTALLED__", {
    value: true,
    configurable: false,
    enumerable: false,
    writable: false
  });

  function defMethod(proto, name, fn) {
    if (!proto || name in proto) return;
    Object.defineProperty(proto, name, {
      value: fn,
      writable: true,
      configurable: true,
      enumerable: false
    });
  }

  // --- 1. ES2023 Change Array by Copy (Chrome 110+) ---
  defMethod(Array.prototype, "toSorted", function toSorted(compareFn) {
    if (compareFn !== undefined && typeof compareFn !== "function") {
      throw new TypeError(" compareFn must be a function or undefined");
    }
    var copy = Array.from(this);
    return compareFn ? copy.sort(compareFn) : copy.sort();
  });

  defMethod(Array.prototype, "toReversed", function toReversed() {
    return Array.from(this).reverse();
  });

  defMethod(Array.prototype, "toSpliced", function toSpliced(start, deleteCount) {
    var copy = Array.from(this);
    var args = Array.prototype.slice.call(arguments);
    Array.prototype.splice.apply(copy, args);
    return copy;
  });

  defMethod(Array.prototype, "with", function arrayWith(index, value) {
    var copy = Array.from(this);
    var len = copy.length;
    var rel = Math.trunc(Number(index)) || 0;
    var actual = rel < 0 ? len + rel : rel;
    if (actual < 0 || actual >= len) {
      throw new RangeError("Invalid index: " + index);
    }
    copy[actual] = value;
    return copy;
  });

  var TypedArrayProto = Object.getPrototypeOf(Uint8Array.prototype);
  if (TypedArrayProto) {
    defMethod(TypedArrayProto, "toSorted", function toSorted(compareFn) {
      var copy = new this.constructor(this);
      return compareFn ? copy.sort(compareFn) : copy.sort();
    });
    defMethod(TypedArrayProto, "toReversed", function toReversed() {
      var copy = new this.constructor(this);
      return copy.reverse();
    });
    defMethod(TypedArrayProto, "with", function typedWith(index, value) {
      var copy = new this.constructor(this);
      var len = copy.length;
      var rel = Math.trunc(Number(index)) || 0;
      var actual = rel < 0 ? len + rel : rel;
      if (actual < 0 || actual >= len) throw new RangeError("Invalid index");
      copy[actual] = value;
      return copy;
    });
  }

  // --- 2. ES2024 Object.groupBy / Map.groupBy / Promise.withResolvers ---
  if (!Object.groupBy) {
    Object.defineProperty(Object, "groupBy", {
      value: function groupBy(items, callbackFn) {
        var obj = Object.create(null);
        var idx = 0;
        for (var item of items) {
          var key = String(callbackFn(item, idx++));
          if (!(key in obj)) obj[key] = [];
          obj[key].push(item);
        }
        return obj;
      },
      writable: true,
      configurable: true
    });
  }

  if (typeof Map !== "undefined" && !Map.groupBy) {
    Object.defineProperty(Map, "groupBy", {
      value: function groupBy(items, callbackFn) {
        var map = new Map();
        var idx = 0;
        for (var item of items) {
          var key = callbackFn(item, idx++);
          var bucket = map.get(key);
          if (!bucket) {
            bucket = [];
            map.set(key, bucket);
          }
          bucket.push(item);
        }
        return map;
      },
      writable: true,
      configurable: true
    });
  }

  if (typeof Promise !== "undefined" && !Promise.withResolvers) {
    Object.defineProperty(Promise, "withResolvers", {
      value: function withResolvers() {
        var resolve, reject;
        var promise = new Promise(function (res, rej) {
          resolve = res;
          reject = rej;
        });
        return { promise: promise, resolve: resolve, reject: reject };
      },
      writable: true,
      configurable: true
    });
  }

  if (!Array.fromAsync) {
    Object.defineProperty(Array, "fromAsync", {
      value: async function fromAsync(asyncItems, mapFn, thisArg) {
        var result = [];
        var i = 0;
        for await (var item of asyncItems) {
          result.push(mapFn ? await mapFn.call(thisArg, item, i++) : item);
        }
        return result;
      },
      writable: true,
      configurable: true
    });
  }

  // --- 3. URL.canParse / URL.parse / Promise.try / RegExp.escape / Error.isError / AbortSignal.any ---
  if (typeof URL !== "undefined" && !URL.canParse) {
    Object.defineProperty(URL, "canParse", {
      value: function canParse(url, base) {
        try {
          if (base !== undefined) {
            new URL(url, base);
          } else {
            new URL(url);
          }
          return true;
        } catch (_e) {
          return false;
        }
      },
      writable: true,
      configurable: true
    });
  }

  if (typeof URL !== "undefined" && !URL.parse) {
    Object.defineProperty(URL, "parse", {
      value: function parse(url, base) {
        try {
          return base !== undefined ? new URL(url, base) : new URL(url);
        } catch (_e) {
          return null;
        }
      },
      writable: true,
      configurable: true
    });
  }

  if (typeof Promise !== "undefined" && !Promise.try) {
    Object.defineProperty(Promise, "try", {
      value: function promiseTry(fn) {
        var args = Array.prototype.slice.call(arguments, 1);
        return new Promise(function (resolve) {
          resolve(fn.apply(undefined, args));
        });
      },
      writable: true,
      configurable: true
    });
  }

  if (typeof RegExp !== "undefined" && !RegExp.escape) {
    Object.defineProperty(RegExp, "escape", {
      value: function escape(str) {
        return String(str).replace(/[\\^$*+?.()|[\]{}]/g, "\\$&");
      },
      writable: true,
      configurable: true
    });
  }

  if (typeof Error !== "undefined" && !Error.isError) {
    Object.defineProperty(Error, "isError", {
      value: function isError(val) {
        return val instanceof Error || Object.prototype.toString.call(val) === "[object Error]";
      },
      writable: true,
      configurable: true
    });
  }

  if (typeof AbortSignal !== "undefined" && !AbortSignal.any) {
    Object.defineProperty(AbortSignal, "any", {
      value: function any(signals) {
        var controller = new AbortController();
        var list = Array.from(signals);
        for (var i = 0; i < list.length; i += 1) {
          var sig = list[i];
          if (sig && sig.aborted) {
            controller.abort(sig.reason);
            return controller.signal;
          }
        }
        function cleanup() {
          for (var j = 0; j < list.length; j += 1) {
            if (list[j]) list[j].removeEventListener("abort", onAbort);
          }
        }
        function onAbort(ev) {
          cleanup();
          controller.abort(ev.target ? ev.target.reason : undefined);
        }
        for (var k = 0; k < list.length; k += 1) {
          if (list[k]) list[k].addEventListener("abort", onAbort, { once: true });
        }
        return controller.signal;
      },
      writable: true,
      configurable: true
    });
  }

  // --- 4. Set Methods (Chrome 122+) ---
  if (typeof Set !== "undefined") {
    defMethod(Set.prototype, "union", function union(other) {
      var out = new Set(this);
      if (other && typeof other.keys === "function") {
        for (var k of other.keys()) out.add(k);
      }
      return out;
    });
    defMethod(Set.prototype, "intersection", function intersection(other) {
      var out = new Set();
      for (var v of this) {
        if (other.has(v)) out.add(v);
      }
      return out;
    });
    defMethod(Set.prototype, "difference", function difference(other) {
      var out = new Set();
      for (var v of this) {
        if (!other.has(v)) out.add(v);
      }
      return out;
    });
    defMethod(Set.prototype, "symmetricDifference", function symmetricDifference(other) {
      var out = new Set(this);
      if (other && typeof other.keys === "function") {
        for (var k of other.keys()) {
          if (out.has(k)) out.delete(k);
          else out.add(k);
        }
      }
      return out;
    });
    defMethod(Set.prototype, "isSubsetOf", function isSubsetOf(other) {
      for (var v of this) {
        if (!other.has(v)) return false;
      }
      return true;
    });
    defMethod(Set.prototype, "isSupersetOf", function isSupersetOf(other) {
      if (other && typeof other.keys === "function") {
        for (var k of other.keys()) {
          if (!this.has(k)) return false;
        }
      }
      return true;
    });
    defMethod(Set.prototype, "isDisjointFrom", function isDisjointFrom(other) {
      for (var v of this) {
        if (other.has(v)) return false;
      }
      return true;
    });
  }

  // Stop here if running inside a Web Worker (no DOM / window).
  if (typeof document === "undefined" || typeof window === "undefined") {
    return;
  }

  // --- 5. Popover API Safe Stubs (Chrome 114+) ---
  if (typeof HTMLElement !== "undefined") {
    defMethod(HTMLElement.prototype, "showPopover", function showPopover() {
      this.setAttribute("data-win7-popover-open", "true");
    });
    defMethod(HTMLElement.prototype, "hidePopover", function hidePopover() {
      this.removeAttribute("data-win7-popover-open");
    });
    defMethod(HTMLElement.prototype, "togglePopover", function togglePopover(force) {
      var open = force !== undefined ? Boolean(force) : !this.hasAttribute("data-win7-popover-open");
      if (open) this.showPopover();
      else this.hidePopover();
      return open;
    });
  }

  // --- 6. Desktop OAuth / Email-Link Loopback Bridge (Preserves `macro://` isolation) ---
  function isMacroDeepLinkCallbackUrl(rawUrl) {
    if (typeof rawUrl !== "string") return false;
    return (
      rawUrl.indexOf("original_url=macro%3A%2F%2F") !== -1 ||
      rawUrl.indexOf("original_url=macro://") !== -1 ||
      rawUrl.indexOf("original_url=tauri%3A%2F%2F") !== -1 ||
      rawUrl.indexOf("original_url=tauri://") !== -1 ||
      rawUrl.indexOf("original_url=http%3A%2F%2Ftauri.localhost") !== -1 ||
      rawUrl.indexOf("original_url=http://tauri.localhost") !== -1 ||
      rawUrl.indexOf("redirect_uri=macro%3A%2F%2F") !== -1 ||
      rawUrl.indexOf("redirect_uri=macro://") !== -1
    );
  }

  function wrapTauriInternals(internals) {
    if (!internals || typeof internals.invoke !== "function" || internals.__win7Wrapped) return;
    var origInvoke = internals.invoke.bind(internals);
    internals.invoke = function win7Invoke(cmd, args, options) {
      if (cmd === "flush_launch_deep_link") {
        origInvoke("plugin:event|emit", { event: "win7://flush-launch-link", payload: {} });
      }
      if (
        (cmd === "plugin:opener|open_url" || cmd === "open_external_url") &&
        args &&
        typeof args.url === "string" &&
        isMacroDeepLinkCallbackUrl(args.url)
      ) {
        return Promise.resolve(
          origInvoke(
            "plugin:event|emit",
            {
              event: "win7://open-auth-loopback",
              payload: { url: args.url }
            },
            options
          )
        ).then(function () {
          return cmd === "open_external_url" ? true : null;
        });
      }
      return origInvoke(cmd, args, options);
    };
    Object.defineProperty(internals, "__win7Wrapped", { value: true, enumerable: false });
  }

  if (window.__TAURI_INTERNALS__) {
    wrapTauriInternals(window.__TAURI_INTERNALS__);
  } else {
    var currentInternals = undefined;
    Object.defineProperty(window, "__TAURI_INTERNALS__", {
      configurable: true,
      enumerable: true,
      get: function () {
        return currentInternals;
      },
      set: function (val) {
        currentInternals = val;
        wrapTauriInternals(val);
      }
    });
  }

  // --- 7. CSS OKLCH / OKLab / color-mix() Runtime Resolver for Chromium 109 ---
  var supportsColorMix =
    typeof CSS !== "undefined" &&
    typeof CSS.supports === "function" &&
    CSS.supports("color", "color-mix(in oklch, red 50%, blue)");

  if (!supportsColorMix) {
    installCssColorMixAndOklchCompat();
  }

  function clamp01(x) {
    return x < 0 ? 0 : x > 1 ? 1 : x;
  }

  function linearToSrgb(c) {
    var abs = Math.abs(c);
    var out = abs <= 0.0031308 ? 12.92 * abs : 1.055 * Math.pow(abs, 1 / 2.4) - 0.055;
    return c < 0 ? -out : out;
  }

  function srgbToLinear(c) {
    return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4);
  }

  function oklabToSrgb(L, a, b, alpha) {
    var l_ = L + 0.3963377774 * a + 0.2158037573 * b;
    var m_ = L - 0.1055613458 * a - 0.0638541728 * b;
    var s_ = L - 0.0894841775 * a - 1.2914855480 * b;
    var l = l_ * l_ * l_;
    var m = m_ * m_ * m_;
    var s = s_ * s_ * s_;
    var rLin = +4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s;
    var gLin = -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s;
    var bLin = -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s;
    return [
      Math.round(clamp01(linearToSrgb(rLin)) * 255),
      Math.round(clamp01(linearToSrgb(gLin)) * 255),
      Math.round(clamp01(linearToSrgb(bLin)) * 255),
      clamp01(alpha)
    ];
  }

  function srgbToOklab(r255, g255, b255) {
    var r = srgbToLinear(r255 / 255);
    var g = srgbToLinear(g255 / 255);
    var b = srgbToLinear(b255 / 255);
    var l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    var m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    var s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    return [
      0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
      1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
      0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s
    ];
  }

  function formatRgba(rgba) {
    var a = Math.round(rgba[3] * 1000) / 1000;
    if (a >= 1) return "rgb(" + rgba[0] + ", " + rgba[1] + ", " + rgba[2] + ")";
    return "rgba(" + rgba[0] + ", " + rgba[1] + ", " + rgba[2] + ", " + a + ")";
  }

  function parseAlpha(raw) {
    if (!raw) return 1;
    var s = raw.trim();
    if (s.endsWith("%")) return clamp01(parseFloat(s) / 100);
    var n = parseFloat(s);
    return Number.isFinite(n) ? clamp01(n) : 1;
  }

  function parseSimpleColor(expr, varLookup, depth) {
    if (!expr || depth > 8) return null;
    var s = expr.trim();
    if (s === "transparent") return [0, 0, 0, 0];
    if (s === "white" || s === "#fff" || s === "#ffffff") return [255, 255, 255, 1];
    if (s === "black" || s === "#000" || s === "#000000") return [0, 0, 0, 1];

    if (s.startsWith("var(") && s.endsWith(")")) {
      var inner = s.slice(4, -1).trim();
      var comma = inner.indexOf(",");
      var varName = (comma === -1 ? inner : inner.slice(0, comma)).trim();
      var fallback = comma === -1 ? null : inner.slice(comma + 1).trim();
      var resolved = varLookup(varName);
      if (resolved) return parseSimpleColor(resolved, varLookup, depth + 1);
      if (fallback) return parseSimpleColor(fallback, varLookup, depth + 1);
      return null;
    }

    if (s.startsWith("#")) {
      var hex = s.slice(1);
      if (hex.length === 3) {
        return [
          parseInt(hex[0] + hex[0], 16),
          parseInt(hex[1] + hex[1], 16),
          parseInt(hex[2] + hex[2], 16),
          1
        ];
      }
      if (hex.length === 6 || hex.length === 8) {
        return [
          parseInt(hex.slice(0, 2), 16),
          parseInt(hex.slice(2, 4), 16),
          parseInt(hex.slice(4, 6), 16),
          hex.length === 8 ? parseInt(hex.slice(6, 8), 16) / 255 : 1
        ];
      }
    }

    var rgbMatch = /^rgba?\(\s*([0-9.]+)[,\s]+([0-9.]+)[,\s]+([0-9.]+)(?:\s*[,/]\s*([0-9.%]+))?\s*\)$/i.exec(s);
    if (rgbMatch) {
      return [
        Math.round(Number(rgbMatch[1])),
        Math.round(Number(rgbMatch[2])),
        Math.round(Number(rgbMatch[3])),
        parseAlpha(rgbMatch[4])
      ];
    }

    // Relative oklch(from <origin> l c h / alpha)
    var relOklch = /^oklch\(\s*from\s+(.+?)\s+(l|clamp\([^)]+\)|[0-9.%]+)\s+(c|none|[0-9.]+)\s+(h|none|[0-9.]+)(?:\s*\/\s*([0-9.%]+))?\s*\)$/i.exec(s);
    if (relOklch) {
      var baseRgba = parseSimpleColor(relOklch[1], varLookup, depth + 1);
      if (!baseRgba) return null;
      var lab = srgbToOklab(baseRgba[0], baseRgba[1], baseRgba[2]);
      var L = lab[0];
      if (relOklch[2] !== "l") {
        if (relOklch[2].startsWith("clamp(")) {
          var nums = relOklch[2].slice(6, -1).split(",").map(function (p) { return p.trim(); });
          var lo = parseFloat(nums[0]);
          var hi = parseFloat(nums[2]);
          L = Math.max(lo, Math.min(hi, L));
        } else {
          L = relOklch[2].endsWith("%") ? parseFloat(relOklch[2]) / 100 : parseFloat(relOklch[2]);
        }
      }
      var C = Math.hypot(lab[1], lab[2]);
      var H = Math.atan2(lab[2], lab[1]);
      if (relOklch[3] === "none") C = 0;
      else if (relOklch[3] !== "c") C = parseFloat(relOklch[3]);
      if (relOklch[4] !== "h" && relOklch[4] !== "none") {
        H = (parseFloat(relOklch[4]) * Math.PI) / 180;
      }
      var alpha = relOklch[5] ? parseAlpha(relOklch[5]) : baseRgba[3];
      return oklabToSrgb(L, C * Math.cos(H), C * Math.sin(H), alpha);
    }

    var oklchMatch = /^oklch\(\s*([0-9.%]+)\s+([0-9.]+)\s+([0-9.]+)(?:deg)?(?:\s*\/\s*([0-9.%]+))?\s*\)$/i.exec(s);
    if (oklchMatch) {
      var lVal = oklchMatch[1].endsWith("%") ? parseFloat(oklchMatch[1]) / 100 : parseFloat(oklchMatch[1]);
      var cVal = parseFloat(oklchMatch[2]);
      var hRad = (parseFloat(oklchMatch[3]) * Math.PI) / 180;
      return oklabToSrgb(lVal, cVal * Math.cos(hRad), cVal * Math.sin(hRad), parseAlpha(oklchMatch[4]));
    }

    if (s.startsWith("color-mix(") && s.endsWith(")")) {
      return evalColorMixExpr(s, varLookup, depth + 1);
    }

    return null;
  }

  function splitTopLevelCommas(str) {
    var parts = [];
    var depth = 0;
    var start = 0;
    for (var i = 0; i < str.length; i += 1) {
      var ch = str[i];
      if (ch === "(") depth += 1;
      else if (ch === ")") depth -= 1;
      else if (ch === "," && depth === 0) {
        parts.push(str.slice(start, i).trim());
        start = i + 1;
      }
    }
    parts.push(str.slice(start).trim());
    return parts;
  }

  function splitColorAndPercent(arg) {
    var m = /^(.*?)\s+([0-9.]+)%\s*$/.exec(arg.trim());
    if (m) return { color: m[1].trim(), pct: parseFloat(m[2]) / 100 };
    return { color: arg.trim(), pct: null };
  }

  function evalColorMixExpr(expr, varLookup, depth) {
    var inner = expr.slice(10, -1).trim();
    var args = splitTopLevelCommas(inner);
    if (args.length < 3) return null;
    var a1 = splitColorAndPercent(args[1]);
    var a2 = splitColorAndPercent(args[2]);
    var c1 = parseSimpleColor(a1.color, varLookup, depth + 1);
    var c2 = parseSimpleColor(a2.color, varLookup, depth + 1);
    if (!c1 || !c2) return null;

    var p1 = a1.pct;
    var p2 = a2.pct;
    if (p1 === null && p2 === null) {
      p1 = 0.5;
      p2 = 0.5;
    } else if (p1 === null) {
      p1 = 1 - p2;
    } else if (p2 === null) {
      p2 = 1 - p1;
    }
    var sum = p1 + p2;
    if (sum <= 0) return [0, 0, 0, 0];
    var w1 = p1 / sum;
    var w2 = p2 / sum;
    var alphaMultiplier = sum < 1 ? sum : 1;

    var outAlpha = (c1[3] * w1 + c2[3] * w2) * alphaMultiplier;
    if (outAlpha <= 0) return [0, 0, 0, 0];

    // Premultiplied alpha interpolation in OKLab space
    var lab1 = srgbToOklab(c1[0], c1[1], c1[2]);
    var lab2 = srgbToOklab(c2[0], c2[1], c2[2]);
    var pa1 = c1[3] * w1;
    var pa2 = c2[3] * w2;
    var denom = pa1 + pa2;
    var L = (lab1[0] * pa1 + lab2[0] * pa2) / denom;
    var a = (lab1[1] * pa1 + lab2[1] * pa2) / denom;
    var b = (lab1[2] * pa1 + lab2[2] * pa2) / denom;
    return oklabToSrgb(L, a, b, outAlpha);
  }

  function rewriteUnsupportedColorsInText(rawCssText, varLookup) {
    if (
      rawCssText.indexOf("color-mix(") === -1 &&
      rawCssText.indexOf("oklch(") === -1 &&
      rawCssText.indexOf("oklab(") === -1
    ) {
      return null;
    }
    var out = "";
    var idx = 0;
    var tokenRe = /\b(color-mix|oklch|oklab)\(/g;
    var match;
    var changed = false;
    while ((match = tokenRe.exec(rawCssText)) !== null) {
      var start = match.index;
      if (start < idx) continue;
      var openIdx = start + match[1].length;
      var depth = 1;
      var pos = openIdx + 1;
      while (pos < rawCssText.length && depth > 0) {
        if (rawCssText[pos] === "(") depth += 1;
        else if (rawCssText[pos] === ")") depth -= 1;
        pos += 1;
      }
      if (depth === 0) {
        var fullExpr = rawCssText.slice(start, pos);
        var evaluated = parseSimpleColor(fullExpr, varLookup, 0);
        if (evaluated) {
          out += rawCssText.slice(idx, start) + formatRgba(evaluated);
          idx = pos;
          changed = true;
          tokenRe.lastIndex = pos;
        }
      }
    }
    if (!changed) return null;
    out += rawCssText.slice(idx);
    return out;
  }

  function installCssColorMixAndOklchCompat() {
    var scheduled = false;
    function runPass() {
      scheduled = false;
      if (!document.head) return;
      var computedRoot = getComputedStyle(document.documentElement);
      var rawCustomProps = Object.create(null);

      // Collect authored custom property values from same-origin stylesheets
      for (var s = 0; s < document.styleSheets.length; s += 1) {
        var sheet = document.styleSheets[s];
        if (sheet.ownerNode && sheet.ownerNode.id === "macro-win7-css109-compat") continue;
        var rules;
        try {
          rules = sheet.cssRules;
        } catch (_e) {
          continue;
        }
        if (!rules) continue;
        collectVarsFromRules(rules, rawCustomProps);
      }

      function lookupVar(name) {
        if (rawCustomProps[name]) return rawCustomProps[name];
        var live = computedRoot.getPropertyValue(name);
        return live ? live.trim() : "";
      }

      var overrideLines = [];
      for (var s2 = 0; s2 < document.styleSheets.length; s2 += 1) {
        var sheet2 = document.styleSheets[s2];
        if (sheet2.ownerNode && sheet2.ownerNode.id === "macro-win7-css109-compat") continue;
        var rules2;
        try {
          rules2 = sheet2.cssRules;
        } catch (_e2) {
          continue;
        }
        if (!rules2) continue;
        emitOverridesFromRules(rules2, lookupVar, overrideLines);
      }

      var styleEl = document.getElementById("macro-win7-css109-compat");
      if (!styleEl) {
        styleEl = document.createElement("style");
        styleEl.id = "macro-win7-css109-compat";
        document.head.appendChild(styleEl);
      }
      var nextCss = overrideLines.join("\n");
      if (styleEl.textContent !== nextCss) {
        styleEl.textContent = nextCss;
      }
    }

    function collectVarsFromRules(rules, map) {
      for (var i = 0; i < rules.length; i += 1) {
        var rule = rules[i];
        if (rule.cssRules) {
          collectVarsFromRules(rule.cssRules, map);
          continue;
        }
        if (rule.style && (rule.selectorText === ":root" || rule.selectorText === "html")) {
          for (var j = 0; j < rule.style.length; j += 1) {
            var prop = rule.style[j];
            if (prop.startsWith("--")) {
              map[prop] = rule.style.getPropertyValue(prop).trim();
            }
          }
        }
      }
    }

    function emitOverridesFromRules(rules, lookupVar, out) {
      for (var i = 0; i < rules.length; i += 1) {
        var rule = rules[i];
        if (rule.type === CSSRule.MEDIA_RULE) {
          var inner = [];
          emitOverridesFromRules(rule.cssRules, lookupVar, inner);
          if (inner.length > 0) {
            out.push("@media " + rule.conditionText + " {\n" + inner.join("\n") + "\n}");
          }
          continue;
        }
        if (rule.cssRules) {
          emitOverridesFromRules(rule.cssRules, lookupVar, out);
          continue;
        }
        if (!rule.cssText || !rule.selectorText) continue;
        var brace = rule.cssText.indexOf("{");
        if (brace === -1) continue;
        var body = rule.cssText.slice(brace + 1, -1);
        var rewritten = rewriteUnsupportedColorsInText(body, lookupVar);
        if (rewritten) {
          out.push(rule.selectorText + " { " + rewritten + " }");
        }
      }
    }

    function schedulePass() {
      if (scheduled) return;
      scheduled = true;
      requestAnimationFrame(runPass);
    }

    if (document.readyState === "loading") {
      document.addEventListener("DOMContentLoaded", schedulePass);
    } else {
      schedulePass();
    }
    window.addEventListener("load", schedulePass);

    var observer = new MutationObserver(schedulePass);
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["class", "data-theme", "style"]
    });
  }
})();
