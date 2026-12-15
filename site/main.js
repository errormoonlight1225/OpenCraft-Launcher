(function () {
  var REPO = "errormoonlight1225/OpenCraft-Launcher";
  var BASE = "https://github.com/" + REPO + "/releases/latest/download/";

  // Every download button points at the latest release's fixed asset names.
  document.querySelectorAll("[data-file]").forEach(function (a) {
    a.href = BASE + a.getAttribute("data-file");
  });

  // Layout switcher.
  var caps = {
    pcl: "顶栏「启动 / 下载 / 设置 / 工具」，左侧账户与启动按钮，右侧是最近游玩和快捷入口。",
    hmcl: "左侧分组导航（账户 / 游戏 / 通用），在侧栏的实例上滚动滚轮就能切换实例，右下角是分体式启动按钮。",
    prism: "工具栏 + 实例网格 + 右侧操作栏，支持右键菜单和快捷键，还有可以开关的猫猫。",
    bakaxl: "Metro 风格的磁贴首页，大标题、平面色块，点哪个磁贴进哪个功能。"
  };
  var names = { pcl: "PCL 风格", hmcl: "HMCL 风格", prism: "Prism 风格", bakaxl: "BakaXL 风格" };
  var img = document.getElementById("layout-img");
  var cap = document.getElementById("layout-cap");
  var tabs = document.querySelectorAll(".tabs button");
  // Preload so switching is instant.
  Object.keys(caps).forEach(function (k) { new Image().src = "img/" + k + ".png"; });
  tabs.forEach(function (b) {
    b.addEventListener("click", function () {
      var k = b.getAttribute("data-shot");
      tabs.forEach(function (t) { t.setAttribute("aria-selected", t === b ? "true" : "false"); });
      img.classList.add("fade");
      setTimeout(function () {
        img.src = "img/" + k + ".png";
        img.alt = names[k] + "界面";
        cap.textContent = caps[k];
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
    var pick = {
      windows: { file: "OpenCraftLauncher-windows-" + (arm ? "arm64" : "x64") + ".exe", label: "下载 Windows 版", sub: (arm ? "arm64" : "x64") + " 安装版 · .exe" },
      mac: { file: "OpenCraftLauncher-macos-universal.zip", label: "下载 macOS 版", sub: "Intel 与 Apple Silicon 通用 · .zip" },
      linux: { file: "OpenCraftLauncher-linux-" + (arm ? "arm64" : "x64") + ".AppImage", label: "下载 Linux 版", sub: (arm ? "arm64" : "x64") + " · .AppImage" }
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
      document.getElementById("ver").textContent = "最新版本 " + v;
      var d = r.published_at ? new Date(r.published_at) : null;
      document.getElementById("ver-line").textContent = " 当前最新：" + v + (d ? "（" + d.getFullYear() + "-" + (d.getMonth() + 1) + "-" + d.getDate() + " 发布）" : "") + "。";
    })
    .catch(function () {});
})();
