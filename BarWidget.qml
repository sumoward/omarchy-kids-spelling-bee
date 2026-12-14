pragma ComponentBehavior: Bound

import QtQuick
import Quickshell
import Quickshell.Io
import qs.Commons as Commons
import qs.Ui

BarWidget {
  id: root
  moduleName: "io.github.sumoward.kids-spelling-bee"

  readonly property int supportedProtocol: 1
  readonly property string backendCommand:
    String(Qt.resolvedUrl("bin/omarchy-kids-spelling-bee-backend")).replace(/^file:\/\//, "")

  property bool backendChecked: false
  property bool backendAvailable: false
  property string backendError: "Run ./build.sh in the plugin directory to compile the Rust backend."
  property string barText: "Bee"
  property string summaryTooltip: "Kids Spelling Bee"
  property int streakDays: 0
  property int remainingGoal: 10
  property int trickyCount: 0
  property bool moduleRefreshPending: false

  readonly property bool showStreakInBar:
    root.settings && root.settings.showStreakInBar !== undefined
      ? Boolean(root.settings.showStreakInBar)
      : true

  readonly property bool opened: panelLoader.item ? panelLoader.item.opened === true : false
  readonly property bool popoutSwitchClosing: panelLoader.item
    ? panelLoader.item.popoutSwitchClosing === true
    : false
  readonly property bool overlayOpen: overlayLoader.item ? overlayLoader.item.opened === true : false

  readonly property Item activeButton:
    (!root.vertical && root.showStreakInBar && root.backendAvailable)
      ? badgeButton
      : iconButton

  implicitWidth: activeButton.implicitWidth
  implicitHeight: activeButton.implicitHeight

  function injectChildren() {
    var panel = panelLoader.item
    if (panel) {
      panel.moduleName = root.moduleName
      panel.bar = root.bar
      panel.settings = root.settings
      panel.anchorItem = root.activeButton
      panel.hostWidget = root
      panel.backendCommand = root.backendCommand
    }
    var overlay = overlayLoader.item
    if (overlay) {
      overlay.moduleName = root.moduleName
      overlay.bar = root.bar
      overlay.hostWidget = root
      overlay.backendCommand = root.backendCommand
    }
  }

  function open() {
    if (panelLoader.item) panelLoader.item.open()
  }

  function close() {
    if (panelLoader.item) panelLoader.item.close()
  }

  function toggle() {
    if (panelLoader.item) panelLoader.item.toggle()
  }

  function openOverlay() {
    close()
    if (overlayLoader.item) overlayLoader.item.open()
  }

  function closeOverlay() {
    if (overlayLoader.item) overlayLoader.item.close()
  }

  function closeForPopoutSwitch() {
    if (panelLoader.item && panelLoader.item.closeForPopoutSwitch) {
      panelLoader.item.closeForPopoutSwitch()
    }
  }

  function refresh() {
    if (moduleProcess.running) {
      moduleRefreshPending = true
      return
    }
    moduleRefreshPending = false
    moduleProcess.running = true
  }

  function flushRefresh() {
    if (!moduleRefreshPending || moduleProcess.running) return
    moduleRefreshPending = false
    moduleProcess.running = true
  }

  function applySummary(raw) {
    var payload
    try {
      payload = JSON.parse(String(raw || ""))
      if (!payload || typeof payload !== "object" || Number(payload.protocol_version) !== root.supportedProtocol) {
        throw new Error("Invalid backend protocol response")
      }
    } catch (e) {
      backendChecked = true
      backendAvailable = false
      backendError = "Backend returned an invalid response. Rebuild with ./build.sh."
      return
    }
    backendChecked = true
    backendAvailable = true
    backendError = ""
    barText = String(payload.bar_text || "★ Bee")
    summaryTooltip = String(payload.tooltip || "Kids Spelling Bee")
    streakDays = Number(payload.streak_days || 0)
    remainingGoal = Number(payload.remaining_goal || 0)
    trickyCount = Number(payload.tricky_count || 0)
    injectChildren()
  }

  onBarChanged: injectChildren()
  onSettingsChanged: injectChildren()
  onActiveButtonChanged: injectChildren()

  Loader {
    id: panelLoader
    active: true
    source: Qt.resolvedUrl("Panel.qml")
    visible: false
    onLoaded: {
      root.injectChildren()
      Qt.callLater(root.injectChildren)
    }
  }

  Loader {
    id: overlayLoader
    active: true
    source: Qt.resolvedUrl("Overlay.qml")
    visible: false
    onLoaded: {
      root.injectChildren()
      Qt.callLater(root.injectChildren)
    }
  }

  IpcHandler {
    target: root.moduleName

    function open(): void { root.open() }
    function close(): void { root.close() }
    function toggle(): void { root.toggle() }
    function overlay(): void { root.openOverlay() }
    function refresh(): void { root.refresh() }
    function status(): string { return root.opened || root.overlayOpen ? "open" : "closed" }
  }

  Process {
    id: moduleProcess
    command: [root.backendCommand, "module"]
    stdout: StdioCollector {
      id: moduleOutput
      waitForEnd: true
    }
    onExited: function(exitCode) {
      if (exitCode === 0) {
        root.applySummary(moduleOutput.text)
      } else {
        root.backendChecked = true
        root.backendAvailable = false
      }
      Qt.callLater(root.flushRefresh)
    }
  }

  Timer {
    interval: 60000
    running: true
    repeat: true
    onTriggered: root.refresh()
  }

  Timer {
    interval: 50
    running: true
    repeat: false
    onTriggered: root.refresh()
  }

  BarIconButton {
    id: iconButton
    anchors.fill: parent
    bar: root.bar
    visible: root.vertical || !root.showStreakInBar || !root.backendAvailable
    text: "★"
    slotSize: Commons.Style.bar.statusSlot
    foreground: root.barForeground || Commons.Color.bar.text
    dimmed: root.backendChecked && !root.backendAvailable
    tooltipText: root.backendChecked && !root.backendAvailable
      ? ("Kids Spelling Bee unavailable\n" + root.backendError)
      : (root.summaryTooltip + "\nLeft-click: Panel · Right-click: Fullscreen Bee")
    onPressed: function(buttonCode) {
      if (buttonCode === Qt.RightButton) root.openOverlay()
      else if (buttonCode === Qt.LeftButton) root.toggle()
    }
  }

  WidgetButton {
    id: badgeButton
    anchors.fill: parent
    bar: root.bar
    visible: !root.vertical && root.showStreakInBar && root.backendAvailable
    text: root.barText
    foreground: root.barForeground || Commons.Color.bar.text
    tooltipText: root.summaryTooltip + "\nLeft-click: Panel · Right-click: Fullscreen Bee"
    onPressed: function(buttonCode) {
      if (buttonCode === Qt.RightButton) root.openOverlay()
      else if (buttonCode === Qt.LeftButton) root.toggle()
    }
  }
}
