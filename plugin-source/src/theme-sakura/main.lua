-- 樱花主题：为每种布局注册浅色 / 深色配色。
local layouts = { pcl = "PCL", hmcl = "HMCL", prism = "Prism", bakaxl = "BakaXL" }
for id, name in pairs(layouts) do
  oc.theme.register({
    id = "sakura-" .. id,
    name = "樱花 · " .. name,
    layout = id,
    accent = "#e86a9a",
    bg = "#fff4f8",
    panel = "#ffffff",
    text = "#4a2a38",
    dark = false,
  })
  oc.theme.register({
    id = "sakura-night-" .. id,
    name = "夜樱 · " .. name,
    layout = id,
    accent = "#f28cb5",
    bg = "#211820",
    panel = "#2d2129",
    text = "#f6e4ec",
    dark = true,
  })
end
oc.tip("安装「樱花主题」后，在「设置 → 个性化」里就能选到樱花和夜樱配色。")
