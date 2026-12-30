# Return only named production functions. Never execute the helper's top-level
# assembly loader, stdin loop or desktop initialization in portable tests.
param([Parameter(Mandatory)][string[]]$Names)
$ErrorActionPreference = 'Stop'
$rust = [IO.File]::ReadAllText((Join-Path $PSScriptRoot '../src/codex_composer.rs'))
$scripts = [regex]::Matches($rust, '(?ms)^[ \t]*const SCRIPT: &str = r#"(.*?)"#;')
if ($scripts.Count -ne 1) { throw 'Expected one embedded composer SCRIPT' }
$tokens = $null
$errors = $null
$ast = [System.Management.Automation.Language.Parser]::ParseInput(
  $scripts[0].Groups[1].Value, [ref]$tokens, [ref]$errors)
if ($errors.Count) { throw "Invalid composer SCRIPT: $($errors[0].Message)" }
$functions = $ast.EndBlock.Statements | Where-Object {
  $_ -is [System.Management.Automation.Language.FunctionDefinitionAst]
}
$definitions = foreach ($name in $Names) {
  $matchesForName = @($functions | Where-Object Name -eq $name)
  if ($matchesForName.Count -ne 1) { throw "Expected one production function: $name" }
  $matchesForName[0].Extent.Text
}
[scriptblock]::Create(($definitions -join [Environment]::NewLine))
