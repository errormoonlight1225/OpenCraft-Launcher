-- 最小插件示例。完整 API 见 docs/PLUGINS.md
oc.log("hello-world 已加载，启动器版本 " .. oc.version .. "，系统 " .. oc.os .. "/" .. oc.arch)

oc.on("startup", function()
  local n = (oc.storage.get("runs") or 0) + 1
  oc.storage.set("runs", n)
end)

oc.on("game:exit", function(ctx)
  if ctx.code ~= 0 then
    oc.notify("游戏退出码 " .. tostring(ctx.code) .. "，可以去「更多 → 日志」看看原因", "warn")
  end
end)

oc.tip("插件可以用 oc.tip() 往「你知道吗」里添加内容，这一条就是 hello-world 插件加的。")

oc.ui.page({
  id = "hello",
  title = "Hello",
  icon = "hand-waving",
  render = function(ui)
    ui.heading("你好，" .. (oc.accounts()[1] and oc.accounts()[1].name or "玩家") .. "！")
    ui.label("启动器已运行 " .. tostring(oc.storage.get("runs") or 0) .. " 次。")
    local name = ui.input("name", "", "输入点什么…")
    if name ~= "" then ui.small("你输入了：" .. name) end
    if ui.button("发个通知") then oc.notify("来自 hello-world 的问候", "info") end
  end,
})
