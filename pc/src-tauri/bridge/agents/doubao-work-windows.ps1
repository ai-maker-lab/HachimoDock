$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

$all = @(Get-Process -Name DoubaoWork -ErrorAction SilentlyContinue)
if ($all.Count -eq 0) { return }

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

[ComImport, Guid("30cbe57d-d9d0-452a-ab13-7ac5ac4825ee"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IDbwUia {
  void CompareElements();
  void CompareRuntimeIds();
  void GetRootElement();
  IDbwUiaElement ElementFromHandle(IntPtr window);
  void ElementFromPoint();
  void GetFocusedElement();
  void GetRootElementBuildCache();
  void ElementFromHandleBuildCache();
  void ElementFromPointBuildCache();
  void GetFocusedElementBuildCache();
  void CreateTreeWalker();
  IDbwUiaTreeWalker GetControlViewWalker();
  void GetContentViewWalker();
  IDbwUiaTreeWalker GetRawViewWalker();
  void GetRawViewCondition();
  void GetControlViewCondition();
  void GetContentViewCondition();
  void CreateCacheRequest();
  void CreateTrueCondition();
  void CreateFalseCondition();
  IDbwUiaCondition CreatePropertyCondition(int propertyId, [MarshalAs(UnmanagedType.Struct)] object value);
}

[ComImport, Guid("352ffba8-0973-437c-a61f-f64cafd81df9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IDbwUiaCondition {}

[ComImport, Guid("4042c624-389c-4afc-a630-9df854a541fc"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IDbwUiaTreeWalker {
  IDbwUiaElement GetParentElement(IDbwUiaElement element);
  IDbwUiaElement GetFirstChildElement(IDbwUiaElement element);
  IDbwUiaElement GetLastChildElement(IDbwUiaElement element);
  IDbwUiaElement GetNextSiblingElement(IDbwUiaElement element);
  IDbwUiaElement GetPreviousSiblingElement(IDbwUiaElement element);
}

[ComImport, Guid("d22108aa-8ac5-49a5-837b-37bbb3d7591e"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IDbwUiaElement {
  void SetFocus();
  [return: MarshalAs(UnmanagedType.SafeArray, SafeArraySubType = VarEnum.VT_I4)]
  int[] GetRuntimeId();
  IDbwUiaElement FindFirst(int scope, IDbwUiaCondition condition);
  IDbwUiaElementArray FindAll(int scope, IDbwUiaCondition condition);
  void FindFirstBuildCache();
  void FindAllBuildCache();
  void BuildUpdatedCache();
  [return: MarshalAs(UnmanagedType.Struct)]
  object GetCurrentPropertyValue(int propertyId);
  void GetCurrentPropertyValueEx();
  void GetCachedPropertyValue();
  void GetCachedPropertyValueEx();
  void GetCurrentPatternAs();
  void GetCachedPatternAs();
  [return: MarshalAs(UnmanagedType.IUnknown)]
  object GetCurrentPattern(int patternId);
}

[ComImport, Guid("14314595-b4bc-4055-95f2-58f2e42c9855"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IDbwUiaElementArray {
  int GetLength();
  IDbwUiaElement GetElement(int index);
}

[ComImport, Guid("a94cd8b1-0844-4cd6-9d2d-640537ab39e9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IDbwUiaValuePattern {
  void SetValue([MarshalAs(UnmanagedType.BStr)] string value);
  [return: MarshalAs(UnmanagedType.BStr)]
  string GetCurrentValue();
}

[ComImport, Guid("828055ad-355b-4435-86d5-3b51c14a9b1b"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
internal interface IDbwUiaLegacyPattern {
  void Select(int flags);
  void DoDefaultAction();
  void SetValue();
  int GetCurrentChildId();
  void GetCurrentName();
  [return: MarshalAs(UnmanagedType.BStr)]
  string GetCurrentValue();
}

public sealed class DoubaoWorkSnapshot {
  public bool AppRunning { get; set; }
  public bool Transient { get; set; }
  public int Pid { get; set; }
  public string SessionId { get; set; }
  public string SessionTitle { get; set; }
  public string State { get; set; }
  public string Content { get; set; }
}

public static class DoubaoWorkUiaProbe {
  private delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
  [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
  [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, EnumWindowsProc lpEnumFunc, IntPtr lParam);
  [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
  [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr hWnd);
  [DllImport("user32.dll")] private static extern bool IsIconic(IntPtr hWnd);
  [DllImport("user32.dll")] private static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetWindowText(IntPtr hWnd, StringBuilder sb, int max);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern int GetClassName(IntPtr hWnd, StringBuilder sb, int max);
  [DllImport("user32.dll")] private static extern IntPtr SendMessageTimeout(IntPtr hWnd, uint msg, UIntPtr wParam, IntPtr lParam, uint flags, uint timeout, out UIntPtr result);
  [DllImport("oleacc.dll")] private static extern int AccessibleObjectFromWindow(IntPtr hWnd, uint idObject, ref Guid riid, out IntPtr ppvObject);
  [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr hWnd, out RECT rect);
  [StructLayout(LayoutKind.Sequential)] private struct RECT { public int Left, Top, Right, Bottom; }

  private static readonly Regex ChatUrlIdRx = new Regex(
    @"^(?:chrome|doubaowork|https?)://[^/]+/chat/([a-zA-Z0-9_-]{1,128})/?(?:[?#].*)?$",
    RegexOptions.IgnoreCase | RegexOptions.Compiled);
  private static readonly Regex ChatUrlAnyRx = new Regex(
    @"^(?:chrome|doubaowork|https?)://[^/]+/chat(?:/|[?#]|$)",
    RegexOptions.IgnoreCase | RegexOptions.Compiled);
  private static readonly Regex ListItemsRx = new Regex(@"(^| )list_items( |$)", RegexOptions.Compiled);
  private static readonly Regex CleanTitleSuffixRx = new Regex(@"\s*[-—–]\s*(豆包工作|DoubaoWork)\s*$", RegexOptions.IgnoreCase | RegexOptions.Compiled);

  private sealed class WinInfo {
    public IntPtr Hwnd;
    public int Pid;
    public string Title;
    public bool IsForeground;
    public bool IsVisible;
    public bool IsIconic;
    public long Area;
  }

  private static IDbwUia CreateUia() {
    // Prefer CUIAutomation8 on Windows 10/11, fall back to CUIAutomation.
    foreach (string clsid in new[] { "e22ad333-b25f-460c-83d0-0581107395c9", "ff48dba4-60ef-4201-aa87-54103eef594e" }) {
      try {
        var t = Type.GetTypeFromCLSID(new Guid(clsid));
        if (t != null) {
          var inst = Activator.CreateInstance(t) as IDbwUia;
          if (inst != null) return inst;
        }
      } catch {}
    }
    return null;
  }

  private static string PropStr(IDbwUiaElement el, int propId) {
    try {
      object v = el.GetCurrentPropertyValue(propId);
      return v as string ?? "";
    } catch { return ""; }
  }

  private static int PropInt(IDbwUiaElement el, int propId) {
    try {
      object v = el.GetCurrentPropertyValue(propId);
      return v is int ? (int)v : 0;
    } catch { return 0; }
  }

  private static string GetDocUrl(IDbwUiaElement doc) {
    string u = PropStr(doc, 30093); // UIA_LegacyIAccessibleValuePropertyId
    if (!string.IsNullOrEmpty(u)) return u;
    try {
      object p = doc.GetCurrentPattern(10018);
      var lp = p as IDbwUiaLegacyPattern;
      if (lp != null) {
        u = lp.GetCurrentValue();
        if (!string.IsNullOrEmpty(u)) return u;
      }
    } catch {}
    u = PropStr(doc, 30045); // UIA_ValueValuePropertyId
    if (!string.IsNullOrEmpty(u)) return u;
    try {
      object p = doc.GetCurrentPattern(10002);
      var vp = p as IDbwUiaValuePattern;
      if (vp != null) {
        u = vp.GetCurrentValue();
        if (!string.IsNullOrEmpty(u)) return u;
      }
    } catch {}
    return "";
  }

  private static IDbwUiaElement FindNode(IDbwUiaTreeWalker walker, IDbwUiaElement root, Func<IDbwUiaElement, bool> test, int limit) {
    var queue = new Queue<IDbwUiaElement>();
    queue.Enqueue(root);
    for (int i = 0; i < limit && queue.Count > 0; i++) {
      var item = queue.Dequeue();
      bool matched = false;
      try { matched = test(item); } catch {}
      if (matched) return item;
      try {
        var child = walker.GetFirstChildElement(item);
        while (child != null && queue.Count < limit) {
          queue.Enqueue(child);
          child = walker.GetNextSiblingElement(child);
        }
      } catch {}
    }
    return null;
  }

  private static string CollectText(IDbwUiaTreeWalker walker, IDbwUiaElement scope, int limit) {
    var parts = new List<string>();
    int total = 0;
    var queue = new Queue<IDbwUiaElement>();
    queue.Enqueue(scope);
    for (int i = 0; i < limit && queue.Count > 0; i++) {
      var item = queue.Dequeue();
      int ct = PropInt(item, 30003);
      if (ct == 50000) continue; // skip buttons
      if (ct == 50020) { // Text
        string t = PropStr(item, 30005).Trim();
        if (!string.IsNullOrEmpty(t)) {
          parts.Add(t);
          total += t.Length + 1;
          if (total >= 240) break;
        }
        continue;
      }
      try {
        var child = walker.GetFirstChildElement(item);
        while (child != null && queue.Count < limit) {
          queue.Enqueue(child);
          child = walker.GetNextSiblingElement(child);
        }
      } catch {}
    }
    string joined = Regex.Replace(string.Join(" ", parts.ToArray()), @"\s+", " ").Trim();
    return joined.Length > 240 ? joined.Substring(0, 240) : joined;
  }

  private static string Fnv1aHex(string text) {
    uint hash = 2166136261u;
    foreach (char ch in text) {
      hash ^= (uint)ch;
      hash *= 16777619u;
    }
    return hash.ToString("x8");
  }

  private static string CleanTitle(string raw) {
    if (string.IsNullOrWhiteSpace(raw)) return "";
    string t = CleanTitleSuffixRx.Replace(raw.Trim(), "").Trim();
    string lower = t.ToLowerInvariant();
    if (lower == "" || lower == "豆包工作" || lower == "doubaowork" || lower == "新对话" || lower == "new chat") return "";
    return t.Length > 120 ? t.Substring(0, 120) : t;
  }

  private static List<IDbwUiaElement> CollectDocs(IDbwUia uia, IDbwUiaCondition docCond, IntPtr hwnd) {
    var docs = new List<IDbwUiaElement>();
    var renderers = new List<IntPtr>();
    EnumChildWindows(hwnd, (child, lp) => {
      var cls = new StringBuilder(128);
      GetClassName(child, cls, 128);
      if (cls.ToString().IndexOf("Chrome_RenderWidgetHostHWND", StringComparison.OrdinalIgnoreCase) >= 0) {
        renderers.Add(child);
      }
      return true;
    }, IntPtr.Zero);

    Func<bool> scan = () => {
      var roots = new List<IntPtr>();
      foreach (var r in renderers) roots.Add(r);
      roots.Add(hwnd);
      foreach (var h in roots) {
        try {
          var el = uia.ElementFromHandle(h);
          if (el == null) continue;
          if (PropInt(el, 30003) == 50030) {
            docs.Add(el);
            continue;
          }
          var arr = el.FindAll(4, docCond);
          if (arr != null) {
            int len = Math.Min(arr.GetLength(), 16);
            for (int i = 0; i < len; i++) {
              var d = arr.GetElement(i);
              if (d != null) docs.Add(d);
            }
          }
          if (docs.Count > 0) return true;
        } catch {}
      }
      return docs.Count > 0;
    };

    if (!scan() && renderers.Count > 0) {
      var iid = new Guid("618736E0-3C3D-11CF-810C-00AA00389B71");
      foreach (var r in renderers) {
        UIntPtr res;
        // Wake both MSAA (lParam=1) and Chromium native UIA (UiaRootObjectId=-25).
        SendMessageTimeout(r, 0x003D, UIntPtr.Zero, new IntPtr(1), 0x0001 | 0x0002 | 0x0020, 250, out res);
        SendMessageTimeout(r, 0x003D, UIntPtr.Zero, new IntPtr(-25), 0x0001 | 0x0002 | 0x0020, 250, out res);
        IntPtr acc = IntPtr.Zero;
        try {
          if (AccessibleObjectFromWindow(r, 0xFFFFFFFCu, ref iid, out acc) == 0 && acc != IntPtr.Zero) {
            Marshal.Release(acc);
          }
        } catch {}
      }
      UIntPtr res2;
      SendMessageTimeout(hwnd, 0x003D, UIntPtr.Zero, new IntPtr(1), 0x0001 | 0x0002 | 0x0020, 250, out res2);
      SendMessageTimeout(hwnd, 0x003D, UIntPtr.Zero, new IntPtr(-25), 0x0001 | 0x0002 | 0x0020, 250, out res2);
      System.Threading.Thread.Sleep(250);
      scan();
    }
    return docs;
  }

  public static DoubaoWorkSnapshot Probe() {
    var procs = Process.GetProcessesByName("DoubaoWork");
    if (procs.Length == 0) return null;

    var pids = new HashSet<uint>();
    int fallbackPid = 0;
    try {
      foreach (var p in procs) {
        pids.Add((uint)p.Id);
        if (fallbackPid == 0 && p.MainWindowHandle != IntPtr.Zero) fallbackPid = p.Id;
      }
    } finally {
      foreach (var p in procs) { try { p.Dispose(); } catch {} }
    }

    IntPtr fg = GetForegroundWindow();
    var wins = new List<WinInfo>();
    EnumWindows((hWnd, lp) => {
      uint pid;
      GetWindowThreadProcessId(hWnd, out pid);
      if (!pids.Contains(pid)) return true;
      bool vis = IsWindowVisible(hWnd);
      bool iconic = IsIconic(hWnd);
      var cls = new StringBuilder(128);
      GetClassName(hWnd, cls, 128);
      var title = new StringBuilder(256);
      GetWindowText(hWnd, title, 256);
      RECT rc; GetWindowRect(hWnd, out rc);
      int w = rc.Right - rc.Left, h = rc.Bottom - rc.Top;
      string clsStr = cls.ToString();
      string titleStr = title.ToString();
      if (clsStr.IndexOf("Chrome_WidgetWin", StringComparison.OrdinalIgnoreCase) < 0) return true;
      // Skip 52x52 floating ball / 0x0 helper; keep titled windows (even minimized 157x25) or large windows.
      if (titleStr.Length == 0 && (iconic || w < 300 || h < 200)) return true;
      if (!vis && titleStr.Length == 0) return true;
      wins.Add(new WinInfo {
        Hwnd = hWnd,
        Pid = (int)pid,
        Title = titleStr,
        IsForeground = (hWnd == fg),
        IsVisible = vis,
        IsIconic = iconic,
        Area = iconic ? 0L : Math.Max(0L, (long)w * (long)h)
      });
      return true;
    }, IntPtr.Zero);

    wins.Sort((a, b) => {
      if (a.IsForeground != b.IsForeground) return a.IsForeground ? -1 : 1;
      if (a.IsVisible != b.IsVisible) return a.IsVisible ? -1 : 1;
      if (a.IsIconic != b.IsIconic) return a.IsIconic ? 1 : -1;
      bool aNamed = a.Title.Length > 0, bNamed = b.Title.Length > 0;
      if (aNamed != bNamed) return aNamed ? -1 : 1;
      return b.Area.CompareTo(a.Area);
    });

    if (wins.Count == 0) {
      return new DoubaoWorkSnapshot { AppRunning = true, Pid = fallbackPid };
    }

    var uia = CreateUia();
    if (uia == null) {
      return new DoubaoWorkSnapshot { AppRunning = true, Pid = wins[0].Pid };
    }
    // RawViewWalker is required because Chromium's ControlView prunes generic wrapper
    // <div> elements (.list_items, .v_list_row, .mergedSelectionScope, .message-action-bar-).
    var walker = uia.GetRawViewWalker();
    var docCond = uia.CreatePropertyCondition(30003, 50030);

    IDbwUiaElement chosenDoc = null;
    string chosenChatId = "";
    WinInfo chosenWin = null;
    IDbwUiaElement fallbackDoc = null;
    WinInfo fallbackWin = null;

    bool sawTransientLocal = false;
    int transientPid = 0;
    foreach (var w in wins) {
      var docs = CollectDocs(uia, docCond, w.Hwnd);
      foreach (var doc in docs) {
        string url = GetDocUrl(doc);
        var m = ChatUrlIdRx.Match(url);
        if (m.Success) {
          string cid = m.Groups[1].Value;
          if (cid.StartsWith("local_", StringComparison.OrdinalIgnoreCase)) {
            sawTransientLocal = true;
            if (transientPid == 0) transientPid = w.Pid;
            continue;
          }
          chosenDoc = doc;
          chosenChatId = cid;
          chosenWin = w;
          break;
        }
        if (fallbackDoc == null && (ChatUrlAnyRx.IsMatch(url) || url == "")) {
          fallbackDoc = doc;
          fallbackWin = w;
        }
      }
      if (chosenDoc != null) break;
    }

    if (chosenDoc == null && sawTransientLocal) {
      return new DoubaoWorkSnapshot { AppRunning = true, Transient = true, Pid = transientPid > 0 ? transientPid : wins[0].Pid };
    }
    if (chosenDoc == null && fallbackDoc != null) {
      chosenDoc = fallbackDoc;
      chosenWin = fallbackWin;
    }
    if (chosenDoc == null) {
      return new DoubaoWorkSnapshot { AppRunning = true, Pid = wins[0].Pid };
    }

    // Jump past the left sidebar (panel-*) directly into the active chat pane.
    IDbwUiaElement route = null;
    try { route = chosenDoc.FindFirst(4, uia.CreatePropertyCondition(30011, "chat-route-main")); } catch {}
    if (route == null) {
      route = FindNode(walker, chosenDoc, n => {
        string aid = PropStr(n, 30011);
        if (aid == "chat-route-main") return true;
        string cls = PropStr(n, 30012);
        return cls.IndexOf("chat-route-main", StringComparison.Ordinal) >= 0
            || cls.IndexOf("center-bg-", StringComparison.Ordinal) >= 0;
      }, 300);
    }
    var searchRoot = route ?? chosenDoc;

    IDbwUiaElement list = null;
    try { list = searchRoot.FindFirst(4, uia.CreatePropertyCondition(30012, "list_items")); } catch {}
    if (list == null) {
      list = FindNode(walker, searchRoot, n => ListItemsRx.IsMatch(PropStr(n, 30012)), 2000);
    }
    if (list == null) {
      return new DoubaoWorkSnapshot { AppRunning = true, Pid = chosenWin.Pid };
    }

    string sessionTitle = CleanTitle(chosenWin.Title);
    string sessionId = !string.IsNullOrEmpty(chosenChatId)
      ? chosenChatId
      : (!string.IsNullOrEmpty(sessionTitle) ? ("dbw_" + Fnv1aHex(sessionTitle)) : "doubao-work-active");

    IDbwUiaElement row = null;
    try { row = walker.GetLastChildElement(list); } catch {}
    bool complete = false;
    for (int i = 0; row != null && i < 8; i++) {
      var endBtn = FindNode(walker, row, n => {
        if (PropInt(n, 30003) != 50000) return false;
        string nm = PropStr(n, 30005).Trim();
        return nm == "朗读" || string.Equals(nm, "Read aloud", StringComparison.OrdinalIgnoreCase);
      }, 96);
      if (endBtn != null) complete = true;

      var response = FindNode(walker, row, n => PropStr(n, 30012).IndexOf("mergedSelectionScope", StringComparison.Ordinal) >= 0, 40);
      var user = FindNode(walker, row, n => PropStr(n, 30012).IndexOf("message-action-bar-", StringComparison.Ordinal) >= 0, 40);
      if (response != null || user != null) {
        string state = response == null ? "working" : (complete ? "done" : "speaking");
        string body = CollectText(walker, response ?? row, 150);
        return new DoubaoWorkSnapshot {
          AppRunning = true,
          Pid = chosenWin.Pid,
          SessionId = sessionId,
          SessionTitle = sessionTitle,
          State = state,
          Content = body
        };
      }
      try { row = walker.GetPreviousSiblingElement(row); } catch { break; }
    }

    return new DoubaoWorkSnapshot { AppRunning = true, Pid = chosenWin.Pid };
  }
}
'@

$snap = [DoubaoWorkUiaProbe]::Probe()
if ($null -eq $snap) { return }
if ($snap.SessionId -and $snap.State) {
  $out = @{
    sessionId = $snap.SessionId
    state = $snap.State
    content = if ($null -ne $snap.Content) { $snap.Content } else { '' }
    pid = $snap.Pid
  }
  if ($snap.SessionTitle) { $out.sessionTitle = $snap.SessionTitle }
  $out | ConvertTo-Json -Compress
  return
}
$closed = @{ appRunning = $true }
if ($snap.Transient) { $closed.transient = $true }
if ($snap.Pid -gt 0) { $closed.pid = $snap.Pid }
$closed | ConvertTo-Json -Compress
