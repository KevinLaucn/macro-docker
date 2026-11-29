(function () {
  "use strict";

  var pendingCalls = {};
  var rpcCounter = 0;
  var appState = {
    currentView: "inbox",
    signedIn: false,
    email: "",
    backendUrl: "",
    selectedLinkId: "",
    threads: [],
    drafts: [],
    outbox: [],
    stagedAttachments: [],
    draftSaveTimer: null
  };

  function showToast(text) {
    var box = document.getElementById("toast-container");
    if (!box) return;
    var item = document.createElement("div");
    item.className = "toast-item";
    item.textContent = text;
    box.appendChild(item);
    setTimeout(function () {
      if (item.parentNode) {
        item.parentNode.removeChild(item);
      }
    }, 3600);
  }

  function nativeInvoke(method, params) {
    return new Promise(function (resolve, reject) {
      rpcCounter += 1;
      var id = "rpc_" + String(rpcCounter) + "_" + String(Date.now());
      pendingCalls[id] = { resolve: resolve, reject: reject };
      var payload = JSON.stringify({
        id: id,
        method: method,
        params: params || {}
      });
      if (window.chrome && window.chrome.webview && window.chrome.webview.postMessage) {
        window.chrome.webview.postMessage(payload);
      } else {
        delete pendingCalls[id];
        reject(new Error("当前环境未检测到 WebView2 原生通信桥接。"));
      }
    });
  }

  if (window.chrome && window.chrome.webview) {
    window.chrome.webview.addEventListener("message", function (event) {
      var msg = event.data;
      if (typeof msg === "string") {
        try {
          msg = JSON.parse(msg);
        } catch (_e) {
          return;
        }
      }
      if (!msg) return;

      if (msg.event === "auth_updated") {
        if (msg.ok && msg.data) {
          showToast("浏览器授权登录成功：" + (msg.data.email || ""));
          bootstrapApp();
        } else if (msg.error) {
          showToast("授权回调失败：" + msg.error);
        }
        return;
      }

      var entry = pendingCalls[msg.id];
      if (!entry) return;
      delete pendingCalls[msg.id];
      if (msg.ok) {
        entry.resolve(msg.result);
      } else {
        entry.reject(new Error(msg.error || "原生调用失败"));
      }
    });
  }

  function setOfflineBanner(isOffline, reason) {
    var banner = document.getElementById("offline-banner");
    var textEl = document.getElementById("offline-banner-text");
    if (isOffline) {
      banner.classList.remove("hidden");
      textEl.textContent = "当前处于离线模式 · 正在浏览本地缓存" + (reason ? "（" + reason + "）" : "") + "；待发邮件将在重连后自动幂等补发。";
    } else {
      banner.classList.add("hidden");
    }
  }

  function updateCounts() {
    document.getElementById("badge-drafts").textContent = String(appState.drafts.length);
    var pendingCount = 0;
    for (var i = 0; i < appState.outbox.length; i += 1) {
      if (appState.outbox[i].phase !== "sent") {
        pendingCount += 1;
      }
    }
    document.getElementById("badge-outbox").textContent = String(pendingCount);
  }

  function renderInboxSelector(links, selectedId) {
    var sel = document.getElementById("inbox-selector");
    sel.innerHTML = "";
    if (!links || links.length === 0) {
      sel.classList.add("hidden");
      return;
    }
    sel.classList.remove("hidden");
    for (var i = 0; i < links.length; i += 1) {
      var opt = document.createElement("option");
      opt.value = links[i].id || "";
      opt.textContent = links[i].email_address || links[i].id;
      if ((selectedId && links[i].id === selectedId) || (!selectedId && links[i].is_primary)) {
        opt.selected = true;
      }
      sel.appendChild(opt);
    }
  }

  function renderMainList() {
    var container = document.getElementById("thread-list");
    container.innerHTML = "";

    if (appState.currentView === "drafts") {
      if (appState.drafts.length === 0) {
        container.innerHTML = '<div class="empty-state">暂无本地保存的草稿。</div>';
        return;
      }
      appState.drafts.forEach(function (draft) {
        var card = document.createElement("div");
        card.className = "thread-card";
        card.innerHTML =
          '<div class="thread-top"><span>草稿</span><span>附件 ' + draft.attachments.length + "</span></div>" +
          '<div class="thread-subject"></div>' +
          '<div class="thread-snippet"></div>';
        card.querySelector(".thread-subject").textContent = draft.payload.subject || "(无主题草稿)";
        card.querySelector(".thread-snippet").textContent = "收件人: " + (draft.payload.to || "未填写") + " · " + (draft.payload.body_text || "");
        card.addEventListener("click", function () {
          openComposeWithDraft(draft);
        });
        container.appendChild(card);
      });
      return;
    }

    if (appState.currentView === "outbox") {
      if (appState.outbox.length === 0) {
        container.innerHTML = '<div class="empty-state">发件队列为空。</div>';
        return;
      }
      appState.outbox.forEach(function (item) {
        var card = document.createElement("div");
        card.className = "thread-card";
        var phaseLabel = {
          queued: "离线排队中",
          uploading: "正在上传草稿/附件",
          sending: "正在投递（幂等保护）",
          sent: "已成功发送",
          failed_permanent: "发送被拒绝"
        }[item.phase] || item.phase;
        card.innerHTML =
          '<div class="thread-top"><span></span><span>尝试 ' + item.attempts + " 次</span></div>" +
          '<div class="thread-subject"></div>' +
          '<div class="thread-snippet"></div>';
        card.querySelector(".thread-top span").textContent = phaseLabel;
        card.querySelector(".thread-subject").textContent = item.payload.subject || "(无主题)";
        card.querySelector(".thread-snippet").textContent = item.last_error || ("收件人: " + item.payload.to);
        container.appendChild(card);
      });
      return;
    }

    if (!appState.threads || appState.threads.length === 0) {
      container.innerHTML = '<div class="empty-state">当前文件夹暂无邮件记录。</div>';
      return;
    }

    appState.threads.forEach(function (thread) {
      var card = document.createElement("div");
      card.className = "thread-card" + (thread.isRead === false ? " unread" : "");
      var sender = thread.senderName || thread.senderEmail || "未知发件人";
      var dateStr = thread.updatedAt ? String(thread.updatedAt).slice(0, 16).replace("T", " ") : "";
      card.innerHTML =
        '<div class="thread-top"><span class="thread-sender"></span><span></span></div>' +
        '<div class="thread-subject"></div>' +
        '<div class="thread-snippet"></div>';
      var spans = card.querySelectorAll(".thread-top span");
      spans[0].textContent = sender;
      spans[1].textContent = dateStr;
      card.querySelector(".thread-subject").textContent = thread.name || "(无主题)";
      card.querySelector(".thread-snippet").textContent = thread.snippet || "";
      card.addEventListener("click", function () {
        var allCards = container.querySelectorAll(".thread-card");
        for (var idx = 0; idx < allCards.length; idx += 1) {
          allCards[idx].classList.remove("selected");
        }
        card.classList.add("selected");
        card.classList.remove("unread");
        loadThreadDetail(thread.id, thread.name || "(无主题)");
      });
      container.appendChild(card);
    });
  }

  function loadThreadDetail(threadId, subjectFallback) {
    document.getElementById("list-status-hint").textContent = "加载正文中...";
    nativeInvoke("load_thread", { thread_id: threadId })
      .then(function (res) {
        document.getElementById("list-status-hint").textContent = res.offline ? "本地缓存" : "已同步";
        setOfflineBanner(Boolean(res.offline), "");
        document.getElementById("detail-placeholder").classList.add("hidden");
        var detailEl = document.getElementById("detail-content");
        detailEl.classList.remove("hidden");
        document.getElementById("detail-subject").textContent = subjectFallback;
        document.getElementById("detail-meta").textContent = "共 " + res.messages.length + " 封往来邮件";

        var listEl = document.getElementById("detail-messages");
        listEl.innerHTML = "";
        res.messages.forEach(function (msg) {
          var card = document.createElement("div");
          card.className = "message-card";

          var meta = document.createElement("div");
          meta.className = "message-meta";
          var fromObj = msg.from || {};
          var fromText = (fromObj.name ? fromObj.name + " " : "") + "<" + (fromObj.email || "未知") + ">";
          var timeText = msg.created_at || msg.internal_date_ts || "";
          var leftSpan = document.createElement("span");
          leftSpan.textContent = "发件人：" + fromText;
          var rightSpan = document.createElement("span");
          rightSpan.textContent = String(timeText).slice(0, 19).replace("T", " ");
          meta.appendChild(leftSpan);
          meta.appendChild(rightSpan);
          card.appendChild(meta);

          if (msg.body_html_sanitized) {
            // Render HTML email strictly inside a script-disabled sandboxed iframe
            var frame = document.createElement("iframe");
            frame.className = "mail-sandbox-frame";
            frame.setAttribute("sandbox", "");
            frame.srcdoc =
              "<!doctype html><html lang='zh-CN'><head><meta charset='utf-8'><style>body{font-family:Microsoft YaHei,sans-serif;font-size:14px;color:#0f172a;margin:0;word-break:break-word;}</style></head><body>" +
              msg.body_html_sanitized +
              "</body></html>";
            card.appendChild(frame);
          } else {
            var plain = document.createElement("div");
            plain.className = "message-plain";
            plain.textContent = msg.body_text || msg.body_parsed || "(空正文)";
            card.appendChild(plain);
          }

          var atts = msg.attachments || [];
          if (atts.length > 0) {
            var attWrap = document.createElement("div");
            attWrap.className = "attachment-list";
            atts.forEach(function (att) {
              var btn = document.createElement("button");
              btn.type = "button";
              btn.className = "btn btn-sm btn-secondary";
              var fname = att.filename || "attachment.bin";
              btn.textContent = "下载附件：" + fname;
              btn.addEventListener("click", function () {
                nativeInvoke("download_attachment", {
                  attachment_id: att.db_id,
                  filename: fname
                })
                  .then(function (dl) {
                    if (!dl.cancelled) {
                      showToast("附件已保存至：" + dl.saved_path);
                    }
                  })
                  .catch(function (err) {
                    showToast("下载附件失败：" + err.message);
                  });
              });
              attWrap.appendChild(btn);
            });
            card.appendChild(attWrap);
          }

          listEl.appendChild(card);
        });
      })
      .catch(function (err) {
        document.getElementById("list-status-hint").textContent = "离线未缓存";
        showToast(err.message);
      });
  }

  function syncCurrentMailbox() {
    if (appState.currentView === "drafts" || appState.currentView === "outbox") {
      nativeInvoke("list_drafts_and_outbox", {}).then(function (res) {
        appState.drafts = res.drafts || [];
        appState.outbox = res.outbox || [];
        updateCounts();
        renderMainList();
      });
      return;
    }

    document.getElementById("list-status-hint").textContent = "同步中...";
    nativeInvoke("sync_mailbox", { view: appState.currentView })
      .then(function (res) {
        setOfflineBanner(Boolean(res.offline), res.offline_reason || "");
        document.getElementById("list-status-hint").textContent = res.offline ? "离线缓存" : "已同步";
        appState.threads = res.items || [];
        if (res.links) {
          renderInboxSelector(res.links, appState.selectedLinkId);
        }
        if (res.outbox) {
          appState.outbox = res.outbox;
          updateCounts();
        }
        renderMainList();
      })
      .catch(function (err) {
        document.getElementById("list-status-hint").textContent = "同步失败";
        showToast(err.message);
      });
  }

  function renderStagedAttachments() {
    var wrap = document.getElementById("compose-attachments");
    wrap.innerHTML = "";
    appState.stagedAttachments.forEach(function (att, idx) {
      var chip = document.createElement("span");
      chip.className = "chip";
      var label = document.createElement("span");
      label.textContent = att.file_name + " (" + Math.ceil(att.size / 1024) + " KB)";
      var del = document.createElement("button");
      del.type = "button";
      del.textContent = "×";
      del.addEventListener("click", function () {
        appState.stagedAttachments.splice(idx, 1);
        renderStagedAttachments();
        scheduleDraftAutosave();
      });
      chip.appendChild(label);
      chip.appendChild(del);
      wrap.appendChild(chip);
    });
  }

  function collectComposeDraft() {
    return {
      local_id: document.getElementById("compose-local-id").value || "",
      to: document.getElementById("compose-to").value,
      cc: document.getElementById("compose-cc").value,
      bcc: document.getElementById("compose-bcc").value,
      subject: document.getElementById("compose-subject").value,
      body_text: document.getElementById("compose-body").value,
      attachments: appState.stagedAttachments
    };
  }

  function persistDraftNow() {
    var draft = collectComposeDraft();
    if (!draft.to && !draft.subject && !draft.body_text && draft.attachments.length === 0) {
      return Promise.resolve(null);
    }
    return nativeInvoke("save_draft", draft).then(function (saved) {
      if (saved && saved.local_id) {
        document.getElementById("compose-local-id").value = saved.local_id;
        document.getElementById("draft-save-indicator").textContent = "草稿已自动保存至 D 盘";
      }
      return nativeInvoke("list_drafts_and_outbox", {}).then(function (lists) {
        appState.drafts = lists.drafts || [];
        appState.outbox = lists.outbox || [];
        updateCounts();
        return saved;
      });
    });
  }

  function scheduleDraftAutosave() {
    document.getElementById("draft-save-indicator").textContent = "正在保存草稿...";
    if (appState.draftSaveTimer) {
      clearTimeout(appState.draftSaveTimer);
    }
    appState.draftSaveTimer = setTimeout(function () {
      persistDraftNow().catch(function () {});
    }, 300);
  }

  function openComposeWithDraft(draft) {
    document.getElementById("compose-local-id").value = draft ? draft.local_id : "";
    document.getElementById("compose-to").value = draft ? draft.payload.to : "";
    document.getElementById("compose-cc").value = draft ? draft.payload.cc : "";
    document.getElementById("compose-bcc").value = draft ? draft.payload.bcc : "";
    document.getElementById("compose-subject").value = draft ? draft.payload.subject : "";
    document.getElementById("compose-body").value = draft ? draft.payload.body_text : "";
    appState.stagedAttachments = draft && draft.attachments ? draft.attachments.slice() : [];
    renderStagedAttachments();
    document.getElementById("modal-compose").classList.remove("hidden");
  }

  function bootstrapApp() {
    nativeInvoke("bootstrap", {})
      .then(function (info) {
        appState.backendUrl = info.backend_url || "";
        appState.selectedLinkId = info.selected_link_id || "";
        appState.drafts = info.drafts || [];
        appState.outbox = info.outbox || [];
        updateCounts();

        document.getElementById("side-data-root").textContent = info.data_root || "";
        document.getElementById("side-boot-count").textContent = String(info.boot_count || 1);
        document.getElementById("guide-data-dir").textContent = info.data_root || "";
        document.getElementById("input-backend-url").value = appState.backendUrl;

        document.getElementById("g1-os").textContent = info.os_summary || "";
        document.getElementById("g1-wv2").textContent = info.webview2_version || "";
        document.getElementById("g1-sid").textContent = info.user_sid || "";
        document.getElementById("g1-dir").textContent = info.data_root || "";
        document.getElementById("g1-acl").textContent = info.effective_acl_sddl || "";
        document.getElementById("g1-boots").textContent = String(info.boot_count || 1);
        document.getElementById("g1-last-probe").textContent = info.gate1_probe_value || "(尚未写入)";

        if (info.session && info.session.email) {
          appState.signedIn = true;
          appState.email = info.session.email;
          document.getElementById("header-account").textContent = "测试账号：" + info.session.email;
          document.getElementById("btn-logout").classList.remove("hidden");
          renderInboxSelector(info.cached_links || [], appState.selectedLinkId);
          syncCurrentMailbox();
        } else {
          appState.signedIn = false;
          document.getElementById("header-account").textContent = "未登录测试账号";
          document.getElementById("btn-logout").classList.add("hidden");
        }

        if (!info.onboarding_completed) {
          document.getElementById("modal-settings").classList.remove("hidden");
        }
      })
      .catch(function (err) {
        showToast("初始化读取失败：" + err.message);
      });
  }

  function setAuthFeedback(msg) {
    var box = document.getElementById("auth-status-box");
    box.classList.remove("hidden");
    box.textContent = msg;
  }

  // Bind UI events
  document.querySelectorAll(".nav-item").forEach(function (btn) {
    btn.addEventListener("click", function () {
      document.querySelectorAll(".nav-item").forEach(function (b) {
        b.classList.remove("active");
      });
      btn.classList.add("active");
      appState.currentView = btn.getAttribute("data-view") || "inbox";
      var labels = {
        inbox: "收件箱",
        starred: "已加星标",
        sent: "已发送",
        drafts: "本地草稿（重启自动恢复）",
        outbox: "发件队列（重连幂等补发）"
      };
      document.getElementById("current-view-title").textContent = labels[appState.currentView] || "邮件";
      syncCurrentMailbox();
    });
  });

  document.getElementById("inbox-selector").addEventListener("change", function (ev) {
    appState.selectedLinkId = ev.target.value;
    nativeInvoke("select_inbox", { link_id: appState.selectedLinkId }).then(function () {
      syncCurrentMailbox();
    });
  });

  document.getElementById("btn-sync-now").addEventListener("click", syncCurrentMailbox);
  document.getElementById("btn-retry-online").addEventListener("click", function () {
    nativeInvoke("flush_outbox", {})
      .then(function () {
        syncCurrentMailbox();
        showToast("已重新连接测试后端并完成队列检查。");
      })
      .catch(function (err) {
        showToast("重连失败：" + err.message);
      });
  });

  window.addEventListener("online", function () {
    nativeInvoke("flush_outbox", {})
      .then(function () {
        syncCurrentMailbox();
      })
      .catch(function () {});
  });

  document.getElementById("btn-open-settings").addEventListener("click", function () {
    document.getElementById("modal-settings").classList.remove("hidden");
  });

  document.getElementById("btn-close-settings").addEventListener("click", function () {
    var rawUrl = document.getElementById("input-backend-url").value;
    nativeInvoke("complete_onboarding", { backend_url: rawUrl })
      .then(function () {
        document.getElementById("modal-settings").classList.add("hidden");
      })
      .catch(function (err) {
        setAuthFeedback(err.message);
      });
  });

  document.getElementById("btn-save-backend").addEventListener("click", function () {
    var rawUrl = document.getElementById("input-backend-url").value;
    nativeInvoke("save_backend_url", { backend_url: rawUrl })
      .then(function (res) {
        setAuthFeedback("已保存独立测试后端：" + res.backend_url + (res.health ? "（连通性正常）" : "（已保存，当前未连通）"));
      })
      .catch(function (err) {
        setAuthFeedback(err.message);
      });
  });

  document.getElementById("btn-register-protocol").addEventListener("click", function () {
    nativeInvoke("register_protocol", {})
      .then(function (res) {
        setAuthFeedback("已在当前用户注册独立协议 " + res.registered_scheme + "://（不影响现有 macro://）。");
      })
      .catch(function (err) {
        setAuthFeedback(err.message);
      });
  });

  document.getElementById("btn-browser-sso").addEventListener("click", function () {
    nativeInvoke("start_browser_auth", {})
      .then(function (res) {
        setAuthFeedback("已调用系统浏览器打开授权页，请在浏览器完成测试账号授权。本地回调监听：" + res.loopback_callback);
      })
      .catch(function (err) {
        setAuthFeedback(err.message);
      });
  });

  document.getElementById("btn-redeem-code").addEventListener("click", function () {
    var code = document.getElementById("input-session-code").value;
    nativeInvoke("redeem_session_code", { session_code: code })
      .then(function (res) {
        setAuthFeedback("登录成功：" + res.email);
        bootstrapApp();
      })
      .catch(function (err) {
        setAuthFeedback(err.message);
      });
  });

  document.getElementById("btn-password-login").addEventListener("click", function () {
    var email = document.getElementById("input-login-email").value;
    var password = document.getElementById("input-login-password").value;
    nativeInvoke("login_password", { email: email, password: password })
      .then(function (res) {
        document.getElementById("input-login-password").value = "";
        setAuthFeedback("登录成功：" + res.email);
        bootstrapApp();
      })
      .catch(function (err) {
        setAuthFeedback(err.message);
      });
  });

  document.getElementById("btn-logout").addEventListener("click", function () {
    nativeInvoke("logout", {}).then(function () {
      setAuthFeedback("已退出当前测试账号。");
      bootstrapApp();
    });
  });

  document.getElementById("btn-open-gate1").addEventListener("click", function () {
    document.getElementById("modal-gate1").classList.remove("hidden");
  });

  document.getElementById("btn-close-gate1").addEventListener("click", function () {
    document.getElementById("modal-gate1").classList.add("hidden");
  });

  document.getElementById("btn-run-gate1").addEventListener("click", function () {
    var val = document.getElementById("input-gate1-probe").value;
    var t0 = Date.now();
    nativeInvoke("gate1_self_test", { probe_value: val })
      .then(function (rep) {
        var elapsed = Date.now() - t0;
        rep.ipc_roundtrip_ms = elapsed;
        document.getElementById("g1-last-probe").textContent = rep.persisted_probe_value;
        document.getElementById("gate1-report-output").textContent = JSON.stringify(rep, null, 2);
        showToast("关口 1 自检通过（往返 " + elapsed + " ms）");
      })
      .catch(function (err) {
        document.getElementById("gate1-report-output").textContent = "自检失败：" + err.message;
      });
  });

  document.getElementById("btn-open-compose").addEventListener("click", function () {
    openComposeWithDraft(appState.drafts.length > 0 ? appState.drafts[0] : null);
  });

  ["compose-to", "compose-cc", "compose-bcc", "compose-subject", "compose-body"].forEach(function (id) {
    document.getElementById(id).addEventListener("input", scheduleDraftAutosave);
  });

  document.getElementById("btn-add-attachment").addEventListener("click", function () {
    nativeInvoke("pick_attachment_dialog", {})
      .then(function (res) {
        if (!res.cancelled) {
          appState.stagedAttachments.push(res);
          renderStagedAttachments();
          scheduleDraftAutosave();
        }
      })
      .catch(function (err) {
        showToast("添加附件失败：" + err.message);
      });
  });

  document.getElementById("btn-close-compose").addEventListener("click", function () {
    persistDraftNow().finally(function () {
      document.getElementById("modal-compose").classList.add("hidden");
      syncCurrentMailbox();
    });
  });

  document.getElementById("btn-discard-draft").addEventListener("click", function () {
    var id = document.getElementById("compose-local-id").value;
    var finish = function () {
      document.getElementById("modal-compose").classList.add("hidden");
      nativeInvoke("list_drafts_and_outbox", {}).then(function (lists) {
        appState.drafts = lists.drafts || [];
        appState.outbox = lists.outbox || [];
        updateCounts();
        renderMainList();
      });
    };
    if (id) {
      nativeInvoke("delete_draft", { local_id: id }).finally(finish);
    } else {
      finish();
    }
  });

  document.getElementById("btn-send-mail").addEventListener("click", function () {
    var draft = collectComposeDraft();
    nativeInvoke("enqueue_and_send", draft)
      .then(function (res) {
        appState.drafts = res.drafts || [];
        appState.outbox = res.outbox || [];
        updateCounts();
        document.getElementById("modal-compose").classList.add("hidden");
        if (res.offline_queued) {
          showToast("当前离线：邮件已安全存入本地发件队列，重连后将自动幂等补发。");
        } else {
          showToast("邮件发送任务已提交处理。");
        }
        syncCurrentMailbox();
      })
      .catch(function (err) {
        var fb = document.getElementById("compose-feedback");
        fb.classList.remove("hidden");
        fb.textContent = err.message;
      });
  });

  bootstrapApp();
})();
