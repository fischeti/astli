-- The demo's Neovim: the Editors guide's `astli lsp` setup, with each
-- diagnostic under its line, in the colours of the terminal beside it, light
-- or dark as `DEMO_THEME` says, and nothing of the user's.

local dark = vim.env.DEMO_THEME == 'dark'

vim.o.background = dark and 'dark' or 'light'
vim.o.termguicolors = true
vim.o.number = true
vim.o.signcolumn = 'no'
vim.o.numberwidth = 3
vim.o.swapfile = false
vim.o.fillchars = 'eob: '
vim.o.shortmess = vim.o.shortmess .. 'I'
-- The cursor rests on the attribute that opens a file, and its bracket would
-- stay lit.
vim.g.loaded_matchparen = 1

-- GitHub's colours, light and dark.
local c = dark and {
  fg = '#e6edf3', bg = '#0d1117', muted = '#8b949e', faint = '#6e7681',
  keyword = '#ff7b72', type = '#ffa657', constant = '#79c0ff', string = '#a5d6ff',
  func = '#d2a8ff', bar = '#161b22', border = '#30363d', error = '#f85149', warn = '#d29922',
} or {
  fg = '#1f2328', bg = '#ffffff', muted = '#57606a', faint = '#8c959f',
  keyword = '#cf222e', type = '#953800', constant = '#0550ae', string = '#0a3069',
  func = '#8250df', bar = '#eaeef2', border = '#d0d7de', error = '#cf222e', warn = '#9a6700',
}
local colors = {
  Normal = { fg = c.fg, bg = c.bg },
  Comment = { fg = c.muted, italic = true },
  Statement = { fg = c.keyword },
  PreProc = { fg = c.keyword },
  Type = { fg = c.type },
  Constant = { fg = c.constant },
  String = { fg = c.string },
  Identifier = { fg = c.fg },
  Function = { fg = c.func },
  Special = { fg = c.constant },
  Operator = { fg = c.fg },
  Delimiter = { fg = c.fg },
  LineNr = { fg = c.faint },
  SignColumn = { bg = c.bg },
  StatusLine = { fg = c.fg, bg = c.bar },
  StatusLineNC = { fg = c.muted, bg = c.bar },
  WinSeparator = { fg = c.border },
  DiagnosticError = { fg = c.error },
  DiagnosticVirtualLinesError = { fg = c.error },
  DiagnosticUnderlineError = { undercurl = true, sp = c.error },
  DiagnosticWarn = { fg = c.warn },
  DiagnosticVirtualLinesWarn = { fg = c.warn },
}
for group, color in pairs(colors) do
  vim.api.nvim_set_hl(0, group, color)
end

-- The terminal beside it rewrites the files, so they are read again as soon
-- as they change rather than when the window next gains focus.
vim.o.autoread = true
vim.uv.new_timer():start(100, 100, vim.schedule_wrap(function()
  vim.cmd('silent! checktime')
end))

vim.diagnostic.config({
  -- Under its line rather than beside it, so the window can be narrow; a
  -- diagnostic's notes follow its first line, and are left out.
  virtual_lines = {
    format = function(d) return d.message:match('[^\n]*') end,
  },
  severity_sort = true,
})

vim.lsp.config('astli', {
  cmd = { 'astli', 'lsp' },
  filetypes = { 'systemverilog', 'verilog' },
  root_markers = { 'astli.toml' },
})
vim.lsp.enable('astli')
