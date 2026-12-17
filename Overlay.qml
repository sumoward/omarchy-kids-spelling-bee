pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Commons as Commons

PanelWindow {
  id: root
  // Financial Times look and feel (Brian, 2026-12-17)
  readonly property color ftPaper: "#fff1e5"
  readonly property color ftCard: "#fff7ef"
  readonly property color ftInk: "#33302e"
  readonly property color ftMuted: "#66605c"
  readonly property color ftClaret: "#990f3d"
  readonly property color ftTeal: "#0d7680"
  readonly property color ftRule: "#ccc1b7"
  readonly property string ftSerif: "Georgia"

  property string moduleName: "io.github.sumoward.kids-spelling-bee"
  property var bar: null
  property var hostWidget: null
  property string backendCommand: ""
  property bool opened: false

  property int nextReqId: 1
  property var pendingCallbacks: ({})
  property var summary: ({})
  property var currentWord: null
  property var currentHint: null
  property int hintLevel: 0
  property var lastAnswer: null
  property string feedbackText: ""

  readonly property color bg: root.ftPaper
  readonly property color fg: root.ftInk
  readonly property color accent: root.ftTeal
  readonly property color surface: root.ftCard
  readonly property color muted: Qt.rgba(fg.r, fg.g, fg.b, 0.65)
  readonly property string uiFont: root.bar ? root.bar.fontFamily : Commons.Style.font.family

  visible: root.opened
  color: Qt.rgba(bg.r, bg.g, bg.b, 0.92)
  anchors {
    top: true
    bottom: true
    left: true
    right: true
  }
  focusable: true

  function open() {
    root.opened = true
    if (root.backendCommand && !overlayDaemon.running) {
      overlayDaemon.running = true
    }
    sendRequest("status", {}, function(resp) {
      if (resp.ok && resp.data) root.summary = resp.data.summary || {}
    })
    fetchNextWord(null)
    Qt.callLater(function() { overlayInput.forceActiveFocus() })
  }

  function close() {
    root.opened = false
    if (root.hostWidget && root.hostWidget.refresh) root.hostWidget.refresh()
  }

  function sendRequest(cmd, params, callback) {
    if (!root.backendCommand) return
    if (!overlayDaemon.running) overlayDaemon.running = true
    var id = String(root.nextReqId++)
    var cbMap = Object.assign({}, root.pendingCallbacks)
    if (callback) cbMap[id] = callback
    root.pendingCallbacks = cbMap
    overlayDaemon.write(JSON.stringify({ id: id, cmd: cmd, params: params || {} }) + "\n")
  }

  function handleLine(line) {
    var trimmed = String(line || "").trim()
    if (!trimmed) return
    var resp
    try { resp = JSON.parse(trimmed) } catch (e) { return }
    var id = resp.id ? String(resp.id) : ""
    var cb = id ? root.pendingCallbacks[id] : null
    if (id && cb) {
      var cbMap = Object.assign({}, root.pendingCallbacks)
      delete cbMap[id]
      root.pendingCallbacks = cbMap
      cb(resp)
    }
  }

  function fetchNextWord(excludeId) {
    sendRequest("next_word", excludeId ? { exclude_word_id: excludeId } : {}, function(resp) {
      if (!resp.ok || !resp.data) return
      root.currentWord = resp.data.word_id ? resp.data : null
      root.currentHint = null
      root.hintLevel = 0
      root.lastAnswer = null
      root.feedbackText = resp.data.message || ""
      overlayInput.text = ""
      if (root.currentWord) speak("word")
    })
  }

  function speak(mode) {
    if (!root.currentWord || !root.currentWord.word_id) return
    sendRequest("speak", { word_id: root.currentWord.word_id, mode: mode || "word" }, function(resp) {
      if (resp.ok && resp.data && !resp.data.spoken) {
        root.feedbackText = resp.data.message || "Offline TTS unavailable."
      }
    })
  }

  function nextHint() {
    if (!root.currentWord || !root.currentWord.word_id) return
    var lvl = Math.min(4, root.hintLevel + 1)
    sendRequest("get_hint", { word_id: root.currentWord.word_id, level: lvl }, function(resp) {
      if (resp.ok && resp.data) {
        root.hintLevel = lvl
        root.currentHint = resp.data
      }
    })
  }

  function submitAnswer() {
    if (!root.currentWord || !root.currentWord.word_id) return
    if (root.lastAnswer && root.lastAnswer.correct) {
      fetchNextWord(root.currentWord.word_id)
      return
    }
    var typed = overlayInput.text.trim()
    if (!typed) {
      speak("word")
      return
    }
    sendRequest("check_answer", {
      word_id: root.currentWord.word_id,
      typed: typed,
      hints_used: root.hintLevel
    }, function(resp) {
      if (!resp.ok || !resp.data) return
      root.lastAnswer = resp.data.answer
      root.summary = resp.data.summary || root.summary
      root.feedbackText = root.lastAnswer.feedback || ""
      if (root.hostWidget && root.hostWidget.refresh) root.hostWidget.refresh()
      if (!root.lastAnswer.correct) overlayInput.selectAll()
    })
  }

  Process {
    id: overlayDaemon
    command: [root.backendCommand, "daemon"]
    stdinEnabled: true
    stdout: SplitParser {
      onRead: function(data) { root.handleLine(data) }
    }
  }

  Rectangle {
    anchors.centerIn: parent
    width: Math.min(parent.width - Commons.Style.space(64), Commons.Style.space(680))
    implicitHeight: cardCol.implicitHeight + Commons.Style.space(48)
    radius: Commons.Style.space(18)
    color: root.surface
    border.color: Qt.rgba(root.fg.r, root.fg.g, root.fg.b, 0.16)
    border.width: 2

    Column {
      id: cardCol
      anchors.left: parent.left
      anchors.right: parent.right
      anchors.top: parent.top
      anchors.margins: Commons.Style.space(24)
      spacing: Commons.Style.space(18)

      RowLayout {
        width: parent.width
        Text {
          text: "★ Kids Spelling Bee"
          color: root.fg
          font.family: root.ftSerif
          font.pixelSize: Commons.Style.space(22)
          font.bold: true
          Layout.fillWidth: true
        }
        Text {
          text: "🔥 " + (root.summary.streak_days || 0) + "d  ·  ★ " + (root.summary.total_stars || 0)
            + "  ·  " + (root.summary.today_completed || 0) + "/" + (root.summary.daily_goal || 10)
          color: root.accent
          font.family: root.uiFont
          font.pixelSize: Commons.Style.space(16)
          font.bold: true
        }
        Rectangle {
          width: Commons.Style.space(64)
          height: Commons.Style.space(30)
          radius: Commons.Style.space(6)
          color: Qt.rgba(root.fg.r, root.fg.g, root.fg.b, 0.1)
          Text {
            anchors.centerIn: parent
            text: "Esc ✕"
            color: root.fg
            font.family: root.uiFont
            font.pixelSize: Commons.Style.font.caption
            font.bold: true
          }
          MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: root.close()
          }
        }
      }

      Text {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        text: root.currentWord ? (root.currentWord.list_name + "  ·  " + root.currentWord.syllable_count + " syllables") : ""
        color: root.muted
        font.family: root.uiFont
        font.pixelSize: Commons.Style.space(15)
      }

      // Giant kid-friendly masked / solved word display
      Text {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        text: {
          if (!root.currentWord) return "No active word lists"
          if (root.lastAnswer && root.lastAnswer.correct) return root.lastAnswer.expected
          if (root.currentHint) return root.currentHint.masked
          return root.currentWord.masked
        }
        color: root.fg
        font.family: root.uiFont
        font.pixelSize: Commons.Style.space(42)
        font.bold: true
        wrapMode: Text.WordWrap
      }

      // Big audio + hint controls
      Row {
        anchors.horizontalCenter: parent.horizontalCenter
        spacing: Commons.Style.space(10)
        visible: root.currentWord !== null

        Repeater {
          model: [
            { label: "🔊 Listen (Ctrl+R)", action: "word" },
            { label: "🐢 Slow (Ctrl+S)", action: "slow" },
            { label: "💬 Sentence", action: "sentence" },
            { label: "💡 Hint " + root.hintLevel + "/4 (Ctrl+H)", action: "hint" }
          ]
          Rectangle {
            id: ovBtn
            required property var modelData
            width: ovTxt.implicitWidth + Commons.Style.space(20)
            height: Commons.Style.space(38)
            radius: Commons.Style.space(8)
            color: Qt.rgba(root.fg.r, root.fg.g, root.fg.b, 0.09)
            border.color: Qt.rgba(root.fg.r, root.fg.g, root.fg.b, 0.2)
            border.width: 1
            Text {
              id: ovTxt
              anchors.centerIn: parent
              text: ovBtn.modelData.label
              color: root.fg
              font.family: root.uiFont
              font.pixelSize: Commons.Style.space(14)
              font.bold: true
            }
            MouseArea {
              anchors.fill: parent
              cursorShape: Qt.PointingHandCursor
              onClicked: {
                if (ovBtn.modelData.action === "hint") root.nextHint()
                else root.speak(ovBtn.modelData.action)
                overlayInput.forceActiveFocus()
              }
            }
          }
        }
      }

      // Phoneme chips
      Flow {
        anchors.horizontalCenter: parent.horizontalCenter
        spacing: Commons.Style.space(8)
        visible: root.currentHint && root.currentHint.phonemes && root.currentHint.phonemes.length > 0

        Repeater {
          model: root.currentHint ? root.currentHint.phonemes : []
          Rectangle {
            id: ovChip
            required property var modelData
            width: ovChipTxt.implicitWidth + Commons.Style.space(18)
            height: Commons.Style.space(32)
            radius: Commons.Style.space(16)
            color: Qt.rgba(root.accent.r, root.accent.g, root.accent.b, 0.22)
            border.color: root.accent
            border.width: 1
            Text {
              id: ovChipTxt
              anchors.centerIn: parent
              text: ovChip.modelData.letters
              color: root.fg
              font.family: root.uiFont
              font.pixelSize: Commons.Style.space(16)
              font.bold: true
            }
          }
        }
      }

      Text {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        visible: root.currentHint !== null
        text: root.currentHint ? root.currentHint.clue_text : ""
        color: root.muted
        font.family: root.uiFont
        font.pixelSize: Commons.Style.space(15)
        wrapMode: Text.WordWrap
      }

      // Giant keyboard-first typing box
      RowLayout {
        width: parent.width
        spacing: Commons.Style.space(12)
        visible: root.currentWord !== null

        Rectangle {
          Layout.fillWidth: true
          height: Commons.Style.space(58)
          radius: Commons.Style.space(12)
          color: root.bg
          border.color: root.accent
          border.width: 2

          TextInput {
            id: overlayInput
            anchors.fill: parent
            anchors.leftMargin: Commons.Style.space(16)
            anchors.rightMargin: Commons.Style.space(16)
            verticalAlignment: TextInput.AlignVCenter
            color: root.fg
            font.family: root.uiFont
            font.pixelSize: Commons.Style.space(28)
            font.bold: true
            Keys.onReturnPressed: root.submitAnswer()
            Keys.onEnterPressed: root.submitAnswer()
            Keys.onEscapePressed: root.close()
            Keys.onPressed: function(event) {
              if ((event.modifiers & Qt.ControlModifier) && event.key === Qt.Key_R) {
                root.speak("word")
                event.accepted = true
              } else if ((event.modifiers & Qt.ControlModifier) && event.key === Qt.Key_S) {
                root.speak("slow")
                event.accepted = true
              } else if ((event.modifiers & Qt.ControlModifier) && event.key === Qt.Key_H) {
                root.nextHint()
                event.accepted = true
              }
            }
          }

          Text {
            anchors.fill: parent
            anchors.leftMargin: Commons.Style.space(16)
            verticalAlignment: Text.AlignVCenter
            text: "Type the spelling word and press Enter..."
            color: root.muted
            font.family: root.uiFont
            font.pixelSize: Commons.Style.space(20)
            visible: overlayInput.text.length === 0
          }
        }

        Rectangle {
          width: Commons.Style.space(120)
          height: Commons.Style.space(58)
          radius: Commons.Style.space(12)
          color: root.accent
          Text {
            anchors.centerIn: parent
            text: (root.lastAnswer && root.lastAnswer.correct) ? "Next →" : "Check ✓"
            color: root.bg
            font.family: root.uiFont
            font.pixelSize: Commons.Style.space(18)
            font.bold: true
          }
          MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: root.submitAnswer()
          }
        }
      }

      Text {
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        visible: root.feedbackText.length > 0
        text: root.feedbackText
        color: (root.lastAnswer && root.lastAnswer.correct) ? "#33bf59" : root.fg
        font.family: root.uiFont
        font.pixelSize: Commons.Style.space(18)
        font.bold: true
        wrapMode: Text.WordWrap
      }
    }
  }
}
