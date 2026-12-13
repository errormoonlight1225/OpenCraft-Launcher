-- 实用工具箱
local function size_of(dir)
  local total = 0
  if not oc.fs.exists(dir) then return 0 end
  for _, name in ipairs(oc.fs.list(dir)) do
    local p = dir .. "/" .. name
    if oc.fs.is_dir(p) then total = total + size_of(p) else total = total + (oc.fs.size(p) or 0) end
  end
  return total
end

local function human(n)
  local units = { "B", "KB", "MB", "GB" }
  local i = 1
  while n >= 1024 and i < #units do n = n / 1024; i = i + 1 end
  return string.format("%.1f %s", n, units[i])
end

local function clean(sub)
  local removed = 0
  for _, inst in ipairs(oc.instances()) do
    local d = inst.dir .. "/" .. sub
    if oc.fs.exists(d) then
      for _, name in ipairs(oc.fs.list(d)) do
        if oc.fs.remove(d .. "/" .. name) then removed = removed + 1 end
      end
    end
  end
  return removed
end

local sizes = nil

oc.ui.action({ title = "清理日志与崩溃报告", run = function()
  local n = clean("logs") + clean("crash-reports")
  oc.notify("已清理 " .. n .. " 个文件", "success")
end })

oc.ui.page({
  id = "main",
  title = "工具箱",
  icon = "toolbox",
  render = function(ui)
    ui.heading("实用工具箱")
    ui.space(4)
    ui.horizontal(function()
      if ui.button("清理日志") then oc.notify("已清理 " .. clean("logs") .. " 个日志文件", "success") end
      if ui.button("清理崩溃报告") then oc.notify("已清理 " .. clean("crash-reports") .. " 个文件", "success") end
      if ui.button("打开游戏目录") then oc.open(oc.paths.game()) end
    end)
    ui.separator()
    ui.label("实例占用空间")
    if ui.button(sizes and "重新统计" or "开始统计") then
      sizes = {}
      for _, inst in ipairs(oc.instances()) do
        sizes[#sizes + 1] = { id = inst.id, size = size_of(inst.dir), dir = inst.dir }
      end
      table.sort(sizes, function(a, b) return a.size > b.size end)
    end
    if sizes then
      for _, s in ipairs(sizes) do
        ui.horizontal(function()
          ui.label(s.id .. "  ·  " .. human(s.size))
          if ui.button("截图") then
            oc.fs.mkdir(s.dir .. "/screenshots")
            oc.open(s.dir .. "/screenshots")
          end
        end)
      end
    end
  end,
})
