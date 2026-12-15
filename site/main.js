(function () {
  var REPO = "errormoonlight1225/OpenCraft-Launcher";
  var BASE = "https://github.com/" + REPO + "/releases/latest/download/";
  var zh = /^zh/i.test(document.documentElement.lang);

  // Remember the language the visitor picked; English is the default.
  document.querySelectorAll("a[data-lang]").forEach(function (a) {
    a.addEventListener("click", function () {
      try { localStorage.setItem("ocl-lang", a.getAttribute("data-lang")); } catch (e) {}
    });
  });

  var T = zh ? {
    caps: {
      pcl: "顶栏「启动 / 下载 / 设置 / 工具」，左侧账户与启动按钮，右侧是最近游玩和快捷入口。",
      hmcl: "左侧分组导航（账户 / 游戏 / 通用），在侧栏的实例上滚动滚轮就能切换实例，右下角是分体式启动按钮。",
      prism: "工具栏 + 实例网格 + 右侧操作栏，支持右键菜单和快捷键，还有可以开关的猫猫。",
      bakaxl: "Metro 风格的磁贴首页，大标题、平面色块，点哪个磁贴进哪个功能。"
    },
    names: { pcl: "PCL 风格界面", hmcl: "HMCL 风格界面", prism: "Prism 风格界面", bakaxl: "BakaXL 风格界面" },
    win: "下载 Windows 版", mac: "下载 macOS 版", linux: "下载 Linux 版",
    winSub: function (a) { return a + " 安装版 · .exe"; },
    macSub: "Intel 与 Apple Silicon 通用 · .zip",
    latest: "最新版本 ",
    line: function (v, d) { return " 当前最新：" + v + (d ? "（" + d + " 发布）" : "") + "。"; }
  } : {
    caps: {
      pcl: "A top bar with Launch / Download / Settings / Tools, your account and the launch button on the left, recent instances and shortcuts on the right.",
      hmcl: "Grouped sidebar navigation (Account / Game / General). Scroll the mouse wheel over the instance in the sidebar to switch instances; a split launch button sits in the bottom right.",
      prism: "Toolbar, instance grid and an action panel on the right, with context menus, keyboard shortcuts and a cat you can toggle.",
      bakaxl: "A Metro-style tile home screen: big headings, flat color blocks, one tile per feature."
    },
    names: { pcl: "PCL-style layout", hmcl: "HMCL-style layout", prism: "Prism-style layout", bakaxl: "BakaXL-style layout" },
    win: "Download for Windows", mac: "Download for macOS", linux: "Download for Linux",
    winSub: function (a) { return a + " installer · .exe"; },
    macSub: "Universal for Intel and Apple Silicon · .zip",
    latest: "Latest release ",
    line: function (v, d) { return " Latest: " + v + (d ? " (released " + d + ")" : "") + "."; }
  };

  // Every download button points at the latest release's fixed asset names.
  document.querySelectorAll("[data-file]").forEach(function (a) {
    a.href = BASE + a.getAttribute("data-file");
  });

  // Layout switcher. Image paths are relative to the page (/ or /zh/).
  var img = document.getElementById("layout-img");
  var cap = document.getElementById("layout-cap");
  var dir = img.getAttribute("src").replace(/[^/]*$/, "");
  var tabs = document.querySelectorAll(".tabs button");
  Object.keys(T.caps).forEach(function (k) { new Image().src = dir + k + ".png"; });
  tabs.forEach(function (b) {
    b.addEventListener("click", function () {
      var k = b.getAttribute("data-shot");
      tabs.forEach(function (t) { t.setAttribute("aria-selected", t === b ? "true" : "false"); });
      img.classList.add("fade");
      setTimeout(function () {
        img.src = dir + k + ".png";
        img.alt = T.names[k];
        cap.textContent = T.caps[k];
        img.classList.remove("fade");
      }, 150);
    });
  });

  // Pick the right file for this computer.
  function detect(cb) {
    var ua = navigator.userAgent;
    var os = /Windows/i.test(ua) ? "windows" : /Mac OS X|Macintosh/i.test(ua) ? "mac" : /Linux|X11/i.test(ua) && !/Android/i.test(ua) ? "linux" : null;
    var arm = /aarch64|arm64/i.test(ua);
    var uad = navigator.userAgentData;
    if (uad && uad.getHighEntropyValues) {
      uad.getHighEntropyValues(["architecture"]).then(function (v) {
        cb(os, arm || v.architecture === "arm");
      }, function () { cb(os, arm); });
    } else {
      cb(os, arm);
    }
  }
  detect(function (os, arm) {
    if (!os) return;
    var a = arm ? "arm64" : "x64";
    var pick = {
      windows: { file: "OpenCraftLauncher-windows-" + a + ".exe", label: T.win, sub: T.winSub(a) },
      mac: { file: "OpenCraftLauncher-macos-universal.zip", label: T.mac, sub: T.macSub },
      linux: { file: "OpenCraftLauncher-linux-" + a + ".AppImage", label: T.linux, sub: a + " · .AppImage" }
    }[os];
    document.getElementById("dl-main").href = BASE + pick.file;
    document.getElementById("dl-label").textContent = pick.label;
    document.getElementById("dl-sub").textContent = pick.sub;
    var card = document.querySelector('.card[data-os="' + os + '"]');
    if (card) card.classList.add("mine");
  });

  // Show the latest version number (optional; the links work without it).
  fetch("https://api.github.com/repos/" + REPO + "/releases/latest")
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(function (r) {
      if (!r || !r.tag_name) return;
      var v = r.tag_name.replace(/^v/i, "");
      document.getElementById("ver").textContent = T.latest + v;
      var d = r.published_at ? new Date(r.published_at) : null;
      var ds = d ? d.getFullYear() + "-" + (d.getMonth() + 1) + "-" + d.getDate() : "";
      document.getElementById("ver-line").textContent = T.line(v, ds);
    })
    .catch(function () {});
})();
