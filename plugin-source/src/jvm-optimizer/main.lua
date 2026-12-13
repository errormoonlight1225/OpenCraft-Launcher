-- JVM 参数优化：在启动前改写 JVM 参数。
local function opt(key, default)
  local v = oc.storage.get(key)
  if v == nil then return default end
  return v
end

local function has(list, prefix)
  for _, a in ipairs(list) do
    if a:sub(1, #prefix) == prefix then return true end
  end
  return false
end

local function remove(list, prefix)
  local out = {}
  for _, a in ipairs(list) do
    if a:sub(1, #prefix) ~= prefix then out[#out + 1] = a end
  end
  return out
end

-- 启动器会传入 java_major；旧版本启动器则按 MC 版本推断
local function java_major(ctx)
  if ctx.java_major then return ctx.java_major end
  local mc = ctx.minecraft or ""
  local minor = tonumber(mc:match("^1%.(%d+)")) or 99
  if minor >= 21 or not mc:match("^1%.") then return 21 end
  if minor >= 18 then return 17 end
  return 8
end

oc.on("launch:before", function(ctx)
  local jvm = ctx.jvm
  local major = java_major(ctx)

  if opt("zgc", false) and major >= 21 then
    -- 用分代 ZGC 替换 G1 相关参数
    for _, p in ipairs({"-XX:+UseG1GC", "-XX:G1", "-XX:MaxGCPauseMillis", "-XX:InitiatingHeapOccupancyPercent", "-XX:+ParallelRefProcEnabled"}) do
      jvm = remove(jvm, p)
    end
    jvm[#jvm + 1] = "-XX:+UseZGC"
    jvm[#jvm + 1] = "-XX:+ZGenerational"
  end

  if opt("pretouch", false) and not has(jvm, "-XX:+AlwaysPreTouch") then
    jvm[#jvm + 1] = "-XX:+AlwaysPreTouch"
  end

  if opt("netty_fix", true) and not has(jvm, "-Dio.netty.allocator.type") then
    jvm[#jvm + 1] = "-Dio.netty.allocator.type=pooled"
  end

  -- Forge/NeoForge 在类加载时较慢：自动创建 CDS 共享归档（需要 Java 19+）
  if opt("cds", true) and major >= 19 and (ctx.loader == "forge" or ctx.loader == "neoforge") then
    local archive = oc.paths.plugin_data .. "/" .. ctx.instance .. ".jsa"
    if not has(jvm, "-XX:SharedArchiveFile") then
      jvm[#jvm + 1] = "-XX:+AutoCreateSharedArchive"
      jvm[#jvm + 1] = "-XX:SharedArchiveFile=" .. archive
    end
  end

  ctx.jvm = jvm
  oc.log("jvm-optimizer: " .. #jvm .. " 个 JVM 参数")
  return ctx
end)

oc.ui.page({
  id = "settings",
  title = "JVM 优化",
  icon = "gauge",
  render = function(ui)
    ui.heading("JVM 参数优化")
    ui.small("这些选项会在每次启动游戏前生效。")
    ui.space(6)
    local function toggle(key, label, default)
      local v = ui.checkbox(key, label, opt(key, default))
      if v ~= opt(key, default) then oc.storage.set(key, v) end
    end
    toggle("zgc", "使用分代 ZGC（Java 21+，低停顿，适合大内存）", false)
    toggle("pretouch", "启动时预分配全部内存（减少游戏中卡顿，启动略慢）", false)
    toggle("netty_fix", "Netty 使用池化内存分配器", true)
    toggle("cds", "Forge / NeoForge 启用类数据共享，加快二次启动（Java 19+）", true)
  end,
})
