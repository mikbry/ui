# Run in Windows PowerShell on an interactive Windows desktop after building
# the windows_uia example. This is a UIA client, not a Narrator test.
param([string]$Executable = "target\debug\examples\windows_uia.exe")
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient
Add-Type -AssemblyName UIAutomationTypes
Add-Type -AssemblyName WindowsBase
$references = @(
    [Windows.Automation.AutomationElement].Assembly.Location
    [Windows.Automation.StructureChangeType].Assembly.Location
    [Windows.Rect].Assembly.Location
)
Add-Type -ReferencedAssemblies $references -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
using System.Windows.Automation;
public static class ClientBounds605 {
    [StructLayout(LayoutKind.Sequential)]
    public struct Point { public int x, y; }
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hwnd, ref Point point);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
}
// UIA delivers callbacks on a thread without a PowerShell runspace.
public sealed class ChildChanges605 : IDisposable {
    private readonly AutomationElement parent;
    private readonly ManualResetEvent changed = new ManualResetEvent(false);
    public ChildChanges605(AutomationElement parent) {
        this.parent = parent;
        Automation.AddStructureChangedEventHandler(parent, TreeScope.Element, OnChange);
    }
    private void OnChange(object sender, StructureChangedEventArgs args) {
        if (args.StructureChangeType == StructureChangeType.ChildrenInvalidated)
            changed.Set();
    }
    public bool Wait() { return changed.WaitOne(15000); }
    public void Dispose() {
        Automation.RemoveStructureChangedEventHandler(parent, OnChange);
    }
}
'@

function Wait-ForUia([scriptblock]$Probe, [string]$Description) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    do {
        $result = & $Probe
        if ($result) { return $result }
        Start-Sleep -Milliseconds 50
    } while ($timer.Elapsed.TotalSeconds -lt 15)
    throw "Timeout waiting for $Description"
}

function Find-ChildNamed([string]$Name) {
    $condition = [Windows.Automation.PropertyCondition]::new(
        [Windows.Automation.AutomationElement]::NameProperty, $Name)
    $root.FindFirst([Windows.Automation.TreeScope]::Descendants, $condition)
}

function Invoke-Button($Element) {
    $Element.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}

function Test-Retired($Element) {
    try {
        $null = $Element.GetCurrentPropertyValue([Windows.Automation.AutomationElement]::NameProperty)
        return $false
    } catch [Windows.Automation.ElementNotAvailableException] {
        return $true
    }
}

$process = Start-Process -FilePath $Executable -PassThru
try {
    $hwnd = Wait-ForUia {
        $process.Refresh()
        if ($process.HasExited) { throw 'Fixture exited during startup' }
        if ($process.MainWindowHandle -ne [IntPtr]::Zero) { $process.MainWindowHandle }
    } 'the WGPU window'
    $root = [Windows.Automation.AutomationElement]::FromHandle($hwnd)
    $button = Wait-ForUia { Find-ChildNamed 'Increment' } 'the first presented button'
    $id = $button.GetRuntimeId() -join ','
    if (!$id -or $button.Current.ControlType -ne [Windows.Automation.ControlType]::Button) {
        throw 'Missing button identity or role'
    }
    $disabled = Find-ChildNamed 'Unavailable'
    if (!$disabled -or $disabled.Current.IsEnabled -or $disabled.Current.IsKeyboardFocusable -or
        $disabled.GetCurrentPropertyValue([Windows.Automation.AutomationElement]::IsInvokePatternAvailableProperty)) {
        throw 'Unexpected disabled button capabilities'
    }
    $origin = New-Object ClientBounds605+Point
    $previous = [ClientBounds605]::SetThreadDpiAwarenessContext([IntPtr](-4))
    try {
        if (![ClientBounds605]::ClientToScreen($hwnd, [ref]$origin)) { throw 'No client origin' }
    } finally {
        if ($previous -ne [IntPtr]::Zero) {
            $null = [ClientBounds605]::SetThreadDpiAwarenessContext($previous)
        }
    }
    $rect = $button.Current.BoundingRectangle
    $scale = [ClientBounds605]::GetDpiForWindow($hwnd) / 96.0 * 1.25
    if ([Math]::Abs($rect.Left - $origin.x) -gt 1 -or [Math]::Abs($rect.Top - $origin.y) -gt 1 -or
        [Math]::Abs($rect.Height - 36 * $scale) -gt 1 -or $rect.Width -le 0) {
        throw "Unexpected client-to-screen bounds $rect at scale $scale"
    }
    $button.SetFocus()
    $null = Wait-ForUia { $button.Current.HasKeyboardFocus } 'observed keyboard focus'
    Invoke-Button $button
    $null = Wait-ForUia { Find-ChildNamed 'Count 1' } 'Invoke and status update'
    if (((Find-ChildNamed 'Increment').GetRuntimeId() -join ',') -ne $id) { throw 'ID changed' }
    $rebind = Find-ChildNamed 'Rebind increment'
    $rebind.SetFocus()
    $null = Wait-ForUia { $rebind.Current.HasKeyboardFocus } 'focus away from Increment'
    $parent = [Windows.Automation.TreeWalker]::RawViewWalker.GetParent($button)
    $changes = [ChildChanges605]::new($parent)
    try {
        Invoke-Button $rebind
        if (!$changes.Wait()) { throw 'No ChildrenInvalidated on the parent of the rebound button' }
        $replacement = Find-ChildNamed 'Increment'
        if (!$replacement -or ($replacement.GetRuntimeId() -join ',') -eq $id -or
            $replacement.Current.HasKeyboardFocus -or !(Test-Retired $button)) {
            throw 'Rebinding did not publish a new unfocused button before notification'
        }
    } finally {
        $changes.Dispose()
    }
    $button = $replacement
    $id = $button.GetRuntimeId() -join ','
    Invoke-Button $button
    $null = Wait-ForUia { Find-ChildNamed 'Count 3' } 'replacement handler'
    $toggle = Find-ChildNamed 'Toggle counter'
    Invoke-Button $toggle
    $null = Wait-ForUia { !(Find-ChildNamed 'Increment') } 'button removal'
    $null = Wait-ForUia { Test-Retired $button } 'retired element'
    Invoke-Button $toggle
    $returned = Wait-ForUia { Find-ChildNamed 'Increment' } 'button restoration'
    if (($returned.GetRuntimeId() -join ',') -eq $id) { throw 'Retired ID reused' }
    if (!$process.CloseMainWindow() -or !$process.WaitForExit(10000) -or $process.ExitCode -ne 0) {
        throw 'Unclean window teardown'
    }
    $null = Wait-ForUia { Test-Retired $returned } 'provider teardown'
    Write-Output 'Windows UI Automation client checks passed.'
} finally {
    if (!$process.HasExited) { $null = $process.CloseMainWindow() }
    $process.Dispose()
}
