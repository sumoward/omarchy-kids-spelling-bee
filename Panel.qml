pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import Quickshell
import Quickshell.Io
import qs.Commons as Commons
import qs.Ui

Panel {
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
  moduleName: "io.github.sumoward.kids-spelling-bee"
  manageIpc: false

  property var anchorItem: null
  property var hostWidget: null
  property string backendCommand: ""

  // Navigation: "practice" | "progress" | "parents"
  property string activeTab: "practice"

  // Backend state
  property int nextReqId: 1
  property var pendingCallbacks: ({})
  property var summary: ({})
  property var stats: ({ trophies: [] })
  property var appSettings: ({ speech_rate: 0.9, daily_goal: 10, tts_backend: "auto" })
  property var currentWord: null
  property var currentHint: null
  property int hintLevel: 0
  property var lastAnswer: null
  property string statusBanner: ""
  property var wordLists: []
  property var trickyWords: []

  // Parent PIN state (kept in memory only while unlocked; never passed on argv)
  property bool pinConfigured: false
  property bool parentUnlocked: false
  property string sessionPin: ""
  property string parentMessage: ""
  property string importFormat: "text"

  readonly property color fg: root.ftInk
  readonly property color accentColor: root.ftTeal
  readonly property color surfaceColor: root.ftCard
  readonly property color mutedColor: Qt.rgba(fg.r, fg.g, fg.b, 0.65)
  readonly property color subtleBg: Qt.rgba(fg.r, fg.g, fg.b, 0.08)
  readonly property color borderCol: Qt.rgba(fg.r, fg.g, fg.b, 0.16)
  readonly property string uiFont: root.bar ? root.bar.fontFamily : Commons.Style.font.family

  function open() {
    root.controller.show()
    ensureDaemon()
    loadInitialData()
  }

  function close() {
    root.controller.hide()
  }

  function switchPanel(direction) {
    if (root.bar && typeof root.bar.switchPanelFrom === "function") {
      return root.bar.switchPanelFrom(root.hostWidget || root, direction)
    }
    return false
  }

  function ensureDaemon() {
    if (!root.backendCommand) return
    if (!daemonProcess.running) {
      daemonProcess.running = true
    }
  }

  function sendRequest(cmd, params, callback) {
    ensureDaemon()
    var id = String(root.nextReqId++)
    var cbMap = Object.assign({}, root.pendingCallbacks)
    if (callback) cbMap[id] = callback
    root.pendingCallbacks = cbMap
    var line = JSON.stringify({ id: id, cmd: cmd, params: params || {} }) + "\n"
    daemonProcess.write(line)
  }

  function handleDaemonLine(line) {
    var trimmed = String(line || "").trim()
    if (!trimmed) return
    var resp
    try {
      resp = JSON.parse(trimmed)
    } catch (e) {
      return
    }
    var id = resp.id ? String(resp.id) : ""
    var cb = id ? root.pendingCallbacks[id] : null
    if (id && cb) {
      var cbMap = Object.assign({}, root.pendingCallbacks)
      delete cbMap[id]
      root.pendingCallbacks = cbMap
      cb(resp)
    }
  }

  function loadInitialData() {
    sendRequest("status", {}, function(resp) {
      if (!resp.ok || !resp.data) return
      root.summary = resp.data.summary || {}
      root.stats = resp.data.stats || { trophies: [] }
      root.appSettings = resp.data.settings || root.appSettings
      root.pinConfigured = Boolean(root.summary.pin_configured)
      if (!root.pinConfigured) root.parentUnlocked = true
      if (root.hostWidget && root.hostWidget.refresh) root.hostWidget.refresh()
    })
    fetchNextWord(null)
    refreshListsAndTricky()
  }

  function refreshListsAndTricky() {
    sendRequest("list_word_lists", {}, function(resp) {
      if (resp.ok && resp.data) root.wordLists = resp.data.lists || []
    })
    sendRequest("tricky_words", {}, function(resp) {
      if (resp.ok && resp.data) root.trickyWords = resp.data.tricky_words || []
    })
  }

  function fetchNextWord(excludeId) {
    var params = excludeId ? { exclude_word_id: excludeId } : {}
    sendRequest("next_word", params, function(resp) {
      if (!resp.ok || !resp.data) return
      root.currentWord = resp.data.word_id ? resp.data : null
      root.currentHint = null
      root.hintLevel = 0
      root.lastAnswer = null
      root.statusBanner = resp.data.message || ""
      answerInput.text = ""
      if (root.currentWord) {
        speakCurrent("word")
      }
    })
  }

  function speakCurrent(mode) {
    if (!root.currentWord || !root.currentWord.word_id) return
    sendRequest("speak", { word_id: root.currentWord.word_id, mode: mode || "word" }, function(resp) {
      if (resp.ok && resp.data && !resp.data.spoken) {
        root.statusBanner = resp.data.message || "Offline TTS unavailable."
      }
    })
  }

  function requestNextHint() {
    if (!root.currentWord || !root.currentWord.word_id) return
    var nextLevel = Math.min(4, root.hintLevel + 1)
    sendRequest("get_hint", { word_id: root.currentWord.word_id, level: nextLevel }, function(resp) {
      if (resp.ok && resp.data) {
        root.hintLevel = nextLevel
        root.currentHint = resp.data
      }
    })
  }

  function submitCurrentAnswer() {
    if (!root.currentWord || !root.currentWord.word_id) return
    if (root.lastAnswer && root.lastAnswer.correct) {
      fetchNextWord(root.currentWord.word_id)
      return
    }
    var typed = answerInput.text.trim()
    if (!typed) {
      speakCurrent("word")
      return
    }
    sendRequest("check_answer", {
      word_id: root.currentWord.word_id,
      typed: typed,
      hints_used: root.hintLevel
    }, function(resp) {
      if (!resp.ok || !resp.data) {
        root.statusBanner = resp.error || "Could not check answer."
        return
      }
      root.lastAnswer = resp.data.answer
      root.summary = resp.data.summary || root.summary
      root.stats = resp.data.stats || root.stats
      root.statusBanner = root.lastAnswer.feedback || ""
      if (root.hostWidget && root.hostWidget.refresh) root.hostWidget.refresh()
      refreshListsAndTricky()
      if (!root.lastAnswer.correct) {
        answerInput.selectAll()
      }
    })
  }

  function verifyParentPin() {
    var entered = pinEntryInput.text
    sendRequest("verify_pin", { pin: entered }, function(resp) {
      if (resp.ok) {
        root.sessionPin = entered
        root.parentUnlocked = true
        root.parentMessage = "Parent mode unlocked."
        pinEntryInput.text = ""
      } else {
        root.parentMessage = resp.error || "Incorrect PIN."
      }
    })
  }

  function saveNewPin() {
    var nextPin = newPinInput.text
    var params = { new_pin: nextPin }
    if (root.pinConfigured) params.current_pin = root.sessionPin
    sendRequest("set_pin", params, function(resp) {
      if (resp.ok) {
        root.pinConfigured = true
        root.sessionPin = nextPin
        root.parentUnlocked = true
        root.parentMessage = "Parent PIN saved (Argon2id hashed)."
        newPinInput.text = ""
      } else {
        root.parentMessage = resp.error || "Failed to update PIN."
      }
    })
  }

  function submitImportList() {
    var params = {
      name: listNameInput.text.trim() || "Weekly Spelling List",
      week_label: listWeekInput.text.trim(),
      grade_level: listGradeInput.text.trim() || "Custom",
      format: root.importFormat,
      content: listContentInput.text,
      activate: true
    }
    if (root.pinConfigured) params.pin = root.sessionPin
    sendRequest("import_list", params, function(resp) {
      if (resp.ok && resp.data) {
        root.parentMessage = "Imported \"" + resp.data.name + "\" (" + resp.data.word_count + " words)."
        listNameInput.text = ""
        listWeekInput.text = ""
        listContentInput.text = ""
        root.summary = resp.data.summary || root.summary
        refreshListsAndTricky()
        fetchNextWord(null)
        if (root.hostWidget && root.hostWidget.refresh) root.hostWidget.refresh()
      } else {
        root.parentMessage = resp.error || "Import failed."
      }
    })
  }

  function toggleListActive(listId, active) {
    var params = { list_id: listId, active: active }
    if (root.pinConfigured) params.pin = root.sessionPin
    sendRequest("set_list_active", params, function(resp) {
      if (resp.ok) {
        refreshListsAndTricky()
        fetchNextWord(null)
        if (root.hostWidget && root.hostWidget.refresh) root.hostWidget.refresh()
      } else {
        root.parentMessage = resp.error || "Could not update list."
      }
    })
  }

  function deleteCustomList(listId) {
    var params = { list_id: listId }
    if (root.pinConfigured) params.pin = root.sessionPin
    sendRequest("delete_list", params, function(resp) {
      if (resp.ok) {
        root.parentMessage = "Deleted word list."
        refreshListsAndTricky()
        fetchNextWord(null)
        if (root.hostWidget && root.hostWidget.refresh) root.hostWidget.refresh()
      } else {
        root.parentMessage = resp.error || "Could not delete list."
      }
    })
  }

  function patchSetting(patch) {
    var params = Object.assign({}, patch)
    if (root.pinConfigured) params.pin = root.sessionPin
    sendRequest("update_settings", params, function(resp) {
      if (resp.ok && resp.data) {
        root.appSettings = resp.data.settings || root.appSettings
        root.summary = resp.data.summary || root.summary
        root.parentMessage = "Settings saved."
        if (root.hostWidget && root.hostWidget.refresh) root.hostWidget.refresh()
      } else {
        root.parentMessage = resp.error || "Could not save settings."
      }
    })
  }

  Process {
    id: daemonProcess
    command: [root.backendCommand, "daemon"]
    stdinEnabled: true
    stdout: SplitParser {
      onRead: function(data) { root.handleDaemonLine(data) }
    }
  }

  KeyboardPanel {
    id: panel
    anchorItem: root.anchorItem
    owner: root.hostWidget || root
    bar: root.bar
    open: root.opened
    focusTarget: root.activeTab === "practice" ? answerInput : keyCatcher
    contentWidth: panel.fittedContentWidth(Commons.Style.space(460))
    contentHeight: panel.fittedContentHeight(Math.min(Commons.Style.space(580), mainCol.implicitHeight))

    Rectangle { anchors.fill: parent; color: root.ftPaper; border.color: root.ftRule; border.width: 1; z: -1 }
    PanelKeyCatcher {
      id: keyCatcher
      anchors.fill: parent
      onCloseRequested: root.close()
      onTabRequested: function(direction) { root.switchPanel(direction) }

      Column {
        id: mainCol
        width: parent.width
        spacing: Commons.Style.space(10)

        // Header + Streak + Fullscreen launch
        RowLayout {
          width: parent.width
          spacing: Commons.Style.space(8)

          Text {
            text: "★ Kids Spelling Bee"
            color: root.fg
            font.family: root.ftSerif
            font.pixelSize: Commons.Style.font.subtitle
            font.bold: true
            Layout.fillWidth: true
          }

          Text {
            text: "🔥 " + (root.summary.streak_days || 0) + "d · ★ " + (root.summary.total_stars || 0)
            color: root.accentColor
            font.family: root.uiFont
            font.pixelSize: Commons.Style.font.body
            font.bold: true
          }

          Rectangle {
            width: fsLabel.implicitWidth + Commons.Style.space(14)
            height: Commons.Style.space(26)
            radius: Commons.Style.space(6)
            color: root.subtleBg
            border.color: root.borderCol
            border.width: 1

            Text {
              id: fsLabel
              anchors.centerIn: parent
              text: "Fullscreen"
              color: root.fg
              font.family: root.uiFont
              font.pixelSize: Commons.Style.font.caption
              font.bold: true
            }

            MouseArea {
              anchors.fill: parent
              cursorShape: Qt.PointingHandCursor
              onClicked: {
                if (root.hostWidget && root.hostWidget.openOverlay) {
                  root.hostWidget.openOverlay()
                }
              }
            }
          }
        }

        // Tab switcher
        Row {
          width: parent.width
          spacing: Commons.Style.space(6)

          Repeater {
            model: [
              { id: "practice", label: "Practice" },
              { id: "progress", label: "Progress & Tricky" },
              { id: "parents", label: root.pinConfigured && !root.parentUnlocked ? "Parents (Locked)" : "Parents" }
            ]

            Rectangle {
              id: tabBtn
              required property var modelData
              readonly property bool selected: root.activeTab === modelData.id
              width: (mainCol.width - Commons.Style.space(12)) / 3
              height: Commons.Style.space(30)
              radius: Commons.Style.space(6)
              color: selected ? root.accentColor : root.subtleBg
              border.color: selected ? root.accentColor : root.borderCol
              border.width: 1

              Text {
                anchors.centerIn: parent
                text: tabBtn.modelData.label
                color: tabBtn.selected ? root.ftPaper : root.fg
                font.family: root.uiFont
                font.pixelSize: Commons.Style.font.caption
                font.bold: true
              }

              MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: {
                  root.activeTab = tabBtn.modelData.id
                  if (root.activeTab === "progress" || root.activeTab === "parents") {
                    root.refreshListsAndTricky()
                  }
                }
              }
            }
          }
        }

        // ==================== PRACTICE TAB ====================
        Column {
          width: parent.width
          visible: root.activeTab === "practice"
          spacing: Commons.Style.space(10)

          // Daily progress bar
          Rectangle {
            width: parent.width
            height: Commons.Style.space(8)
            radius: Commons.Style.space(4)
            color: root.subtleBg

            Rectangle {
              height: parent.height
              radius: parent.radius
              color: root.accentColor
              width: {
                var goal = Math.max(1, Number(root.summary.daily_goal || 10))
                var done = Number(root.summary.today_completed || 0)
                return parent.width * Math.min(1, done / goal)
              }
            }
          }

          // Active word card
          Rectangle {
            width: parent.width
            implicitHeight: wordCardCol.implicitHeight + Commons.Style.space(20)
            radius: Commons.Style.space(10)
            color: root.subtleBg
            border.color: root.borderCol
            border.width: 1

            Column {
              id: wordCardCol
              anchors.left: parent.left
              anchors.right: parent.right
              anchors.top: parent.top
              anchors.margins: Commons.Style.space(10)
              spacing: Commons.Style.space(8)

              RowLayout {
                width: parent.width
                Text {
                  text: root.currentWord ? (root.currentWord.list_name + " · " + root.currentWord.syllable_count + " syl") : "No active words"
                  color: root.mutedColor
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  Layout.fillWidth: true
                }
                Text {
                  visible: root.currentWord !== null
                  text: root.currentWord ? String(root.currentWord.mastery_level || "new").toUpperCase() : ""
                  color: root.accentColor
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  font.bold: true
                }
              }

              // Large kid-friendly masked / revealed word pattern
              Text {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: {
                  if (!root.currentWord) return "Enable a word list in Parents"
                  if (root.lastAnswer && root.lastAnswer.correct) return root.lastAnswer.expected
                  if (root.currentHint) return root.currentHint.masked
                  return root.currentWord.masked
                }
                color: root.fg
                font.family: root.uiFont
                font.pixelSize: Commons.Style.space(26)
                font.bold: true
                wrapMode: Text.WordWrap
              }

              // Audio & Hint action row
              Row {
                anchors.horizontalCenter: parent.horizontalCenter
                spacing: Commons.Style.space(6)
                visible: root.currentWord !== null

                Repeater {
                  model: [
                    { label: "🔊 Listen", action: "word" },
                    { label: "🐢 Slow", action: "slow" },
                    { label: "💬 Sentence", action: "sentence" },
                    { label: "💡 Hint (" + root.hintLevel + "/4)", action: "hint" }
                  ]

                  Rectangle {
                    id: actBtn
                    required property var modelData
                    width: actTxt.implicitWidth + Commons.Style.space(14)
                    height: Commons.Style.space(30)
                    radius: Commons.Style.space(6)
                    color: root.surfaceColor
                    border.color: root.borderCol
                    border.width: 1

                    Text {
                      id: actTxt
                      anchors.centerIn: parent
                      text: actBtn.modelData.label
                      color: root.fg
                      font.family: root.uiFont
                      font.pixelSize: Commons.Style.font.caption
                      font.bold: true
                    }

                    MouseArea {
                      anchors.fill: parent
                      cursorShape: Qt.PointingHandCursor
                      onClicked: {
                        if (actBtn.modelData.action === "hint") root.requestNextHint()
                        else root.speakCurrent(actBtn.modelData.action)
                      }
                    }
                  }
                }
              }

              // Phoneme hint chips
              Flow {
                width: parent.width
                spacing: Commons.Style.space(6)
                visible: root.currentHint && root.currentHint.phonemes && root.currentHint.phonemes.length > 0

                Repeater {
                  model: root.currentHint ? root.currentHint.phonemes : []
                  Rectangle {
                    id: phChip
                    required property var modelData
                    width: phTxt.implicitWidth + Commons.Style.space(12)
                    height: Commons.Style.space(24)
                    radius: Commons.Style.space(12)
                    color: Qt.rgba(root.accentColor.r, root.accentColor.g, root.accentColor.b, 0.2)
                    border.color: root.accentColor
                    border.width: 1

                    Text {
                      id: phTxt
                      anchors.centerIn: parent
                      text: phChip.modelData.letters
                      color: root.fg
                      font.family: root.uiFont
                      font.pixelSize: Commons.Style.font.caption
                      font.bold: true
                    }
                  }
                }
              }

              Text {
                width: parent.width
                visible: root.currentHint !== null
                text: root.currentHint ? root.currentHint.clue_text : ""
                color: root.mutedColor
                font.family: root.uiFont
                font.pixelSize: Commons.Style.font.caption
                wrapMode: Text.WordWrap
                horizontalAlignment: Text.AlignHCenter
              }
            }
          }

          // Kid-friendly large spelling input
          RowLayout {
            width: parent.width
            spacing: Commons.Style.space(8)
            visible: root.currentWord !== null

            Rectangle {
              Layout.fillWidth: true
              height: Commons.Style.space(42)
              radius: Commons.Style.space(8)
              color: root.surfaceColor
              border.color: answerInput.activeFocus ? root.accentColor : root.borderCol
              border.width: answerInput.activeFocus ? 2 : 1

              TextInput {
                id: answerInput
                anchors.fill: parent
                anchors.leftMargin: Commons.Style.space(12)
                anchors.rightMargin: Commons.Style.space(12)
                verticalAlignment: TextInput.AlignVCenter
                color: root.fg
                font.family: root.uiFont
                font.pixelSize: Commons.Style.space(20)
                font.bold: true
                Keys.onReturnPressed: root.submitCurrentAnswer()
                Keys.onEnterPressed: root.submitCurrentAnswer()
                Keys.onEscapePressed: root.close()
              }

              Text {
                anchors.fill: parent
                anchors.leftMargin: Commons.Style.space(12)
                verticalAlignment: Text.AlignVCenter
                text: "Type the word here..."
                color: root.mutedColor
                font.family: root.uiFont
                font.pixelSize: Commons.Style.space(16)
                visible: answerInput.text.length === 0
              }
            }

            Rectangle {
              width: Commons.Style.space(88)
              height: Commons.Style.space(42)
              radius: Commons.Style.space(8)
              color: root.accentColor

              Text {
                anchors.centerIn: parent
                text: (root.lastAnswer && root.lastAnswer.correct) ? "Next →" : "Check"
                color: root.ftPaper
                font.family: root.uiFont
                font.pixelSize: Commons.Style.font.body
                font.bold: true
              }

              MouseArea {
                anchors.fill: parent
                cursorShape: Qt.PointingHandCursor
                onClicked: root.submitCurrentAnswer()
              }
            }
          }

          // Gentle letter-by-letter diff on wrong answer
          Flow {
            width: parent.width
            spacing: Commons.Style.space(4)
            visible: root.lastAnswer !== null && !root.lastAnswer.correct && root.lastAnswer.diff

            Repeater {
              model: root.lastAnswer ? root.lastAnswer.diff : []
              Rectangle {
                id: diffChip
                required property var modelData
                width: Commons.Style.space(26)
                height: Commons.Style.space(28)
                radius: Commons.Style.space(5)
                color: modelData.status === "match"
                  ? Qt.rgba(0.2, 0.75, 0.35, 0.25)
                  : Qt.rgba(0.9, 0.35, 0.3, 0.25)
                border.color: modelData.status === "match" ? "#33bf59" : "#e5594c"
                border.width: 1

                Text {
                  anchors.centerIn: parent
                  text: diffChip.modelData.typed || "_"
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.body
                  font.bold: true
                }
              }
            }
          }

          // Feedback & trophy banner
          Text {
            width: parent.width
            visible: root.statusBanner.length > 0
            text: root.statusBanner
            color: (root.lastAnswer && root.lastAnswer.correct) ? "#33bf59" : root.fg
            font.family: root.uiFont
            font.pixelSize: Commons.Style.font.body
            font.bold: true
            wrapMode: Text.WordWrap
          }

          Repeater {
            model: (root.lastAnswer && root.lastAnswer.new_trophies) ? root.lastAnswer.new_trophies : []
            Rectangle {
              id: trophyToast
              required property var modelData
              width: parent.width
              height: Commons.Style.space(34)
              radius: Commons.Style.space(8)
              color: Qt.rgba(root.accentColor.r, root.accentColor.g, root.accentColor.b, 0.22)
              border.color: root.accentColor
              border.width: 1

              Text {
                anchors.centerIn: parent
                text: trophyToast.modelData.icon + " Trophy Unlocked: " + trophyToast.modelData.title + "!"
                color: root.fg
                font.family: root.uiFont
                font.pixelSize: Commons.Style.font.body
                font.bold: true
              }
            }
          }
        }

        // ==================== PROGRESS & TRICKY TAB ====================
        Column {
          width: parent.width
          visible: root.activeTab === "progress"
          spacing: Commons.Style.space(8)

          Text {
            width: parent.width
            text: "Today: " + (root.summary.today_completed || 0) + "/" + (root.summary.daily_goal || 10)
              + " words · Streak: " + (root.summary.streak_days || 0) + "d (best " + (root.summary.longest_streak_days || 0) + "d)"
            color: root.fg
            font.family: root.uiFont
            font.pixelSize: Commons.Style.font.body
            font.bold: true
          }

          Text {
            text: "Trophies (" + (root.stats.trophies ? root.stats.trophies.length : 0) + ")"
            color: root.mutedColor
            font.family: root.uiFont
            font.pixelSize: Commons.Style.font.caption
            font.bold: true
          }

          Flow {
            width: parent.width
            spacing: Commons.Style.space(6)
            Repeater {
              model: root.stats.trophies || []
              Rectangle {
                id: tBadge
                required property var modelData
                width: tLabel.implicitWidth + Commons.Style.space(12)
                height: Commons.Style.space(26)
                radius: Commons.Style.space(6)
                color: root.subtleBg
                border.color: root.borderCol
                border.width: 1
                Text {
                  id: tLabel
                  anchors.centerIn: parent
                  text: tBadge.modelData.icon + " " + tBadge.modelData.title
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                }
              }
            }
          }

          Text {
            text: "Tricky Words (" + root.trickyWords.length + ")"
            color: root.mutedColor
            font.family: root.uiFont
            font.pixelSize: Commons.Style.font.caption
            font.bold: true
          }

          Text {
            visible: root.trickyWords.length === 0
            text: "No tricky words yet — keep practicing!"
            color: root.mutedColor
            font.family: root.uiFont
            font.pixelSize: Commons.Style.font.caption
          }

          Repeater {
            model: root.trickyWords.slice(0, 8)
            Rectangle {
              id: trickyRow
              required property var modelData
              width: parent.width
              height: Commons.Style.space(32)
              radius: Commons.Style.space(6)
              color: root.subtleBg
              border.color: root.borderCol
              border.width: 1

              RowLayout {
                anchors.fill: parent
                anchors.leftMargin: Commons.Style.space(10)
                anchors.rightMargin: Commons.Style.space(10)
                Text {
                  text: trickyRow.modelData.word
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.body
                  font.bold: true
                }
                Text {
                  Layout.fillWidth: true
                  elide: Text.ElideRight
                  text: (trickyRow.modelData.patterns && trickyRow.modelData.patterns.length > 0)
                    ? trickyRow.modelData.patterns[0].detail
                    : ""
                  color: root.mutedColor
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                }
                Text {
                  text: trickyRow.modelData.accuracy + "%"
                  color: root.accentColor
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  font.bold: true
                }
              }
            }
          }
        }

        // ==================== PARENTS TAB (PIN PROTECTED) ====================
        Column {
          width: parent.width
          visible: root.activeTab === "parents"
          spacing: Commons.Style.space(8)

          // PIN Lock Screen
          Column {
            width: parent.width
            visible: root.pinConfigured && !root.parentUnlocked
            spacing: Commons.Style.space(8)

            Text {
              text: "Enter Parent PIN to manage word lists and settings"
              color: root.fg
              font.family: root.uiFont
              font.pixelSize: Commons.Style.font.body
            }

            RowLayout {
              width: parent.width
              spacing: Commons.Style.space(6)

              Rectangle {
                Layout.fillWidth: true
                height: Commons.Style.space(34)
                radius: Commons.Style.space(6)
                color: root.surfaceColor
                border.color: root.borderCol
                border.width: 1

                TextInput {
                  id: pinEntryInput
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(10)
                  verticalAlignment: TextInput.AlignVCenter
                  echoMode: TextInput.Password
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.body
                  Keys.onReturnPressed: root.verifyParentPin()
                }
              }

              Rectangle {
                width: Commons.Style.space(80)
                height: Commons.Style.space(34)
                radius: Commons.Style.space(6)
                color: root.accentColor
                Text {
                  anchors.centerIn: parent
                  text: "Unlock"
                  color: root.ftPaper
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  font.bold: true
                }
                MouseArea {
                  anchors.fill: parent
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.verifyParentPin()
                }
              }
            }
          }

          // Unlocked Parent Controls
          Column {
            width: parent.width
            visible: !root.pinConfigured || root.parentUnlocked
            spacing: Commons.Style.space(8)

            Text {
              text: "Word Lists (Active lists feed the practice queue)"
              color: root.mutedColor
              font.family: root.uiFont
              font.pixelSize: Commons.Style.font.caption
              font.bold: true
            }

            Repeater {
              model: root.wordLists
              Rectangle {
                id: wlRow
                required property var modelData
                width: parent.width
                height: Commons.Style.space(32)
                radius: Commons.Style.space(6)
                color: root.subtleBg
                border.color: wlRow.modelData.active ? root.accentColor : root.borderCol
                border.width: 1

                RowLayout {
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(8)
                  anchors.rightMargin: Commons.Style.space(8)

                  Text {
                    text: (wlRow.modelData.active ? "● " : "○ ") + wlRow.modelData.name + " (" + wlRow.modelData.word_count + ")"
                    color: root.fg
                    font.family: root.uiFont
                    font.pixelSize: Commons.Style.font.caption
                    Layout.fillWidth: true
                    elide: Text.ElideRight
                  }

                  Text {
                    text: wlRow.modelData.active ? "On" : "Off"
                    color: wlRow.modelData.active ? root.accentColor : root.mutedColor
                    font.family: root.uiFont
                    font.pixelSize: Commons.Style.font.caption
                    font.bold: true
                    MouseArea {
                      anchors.fill: parent
                      cursorShape: Qt.PointingHandCursor
                      onClicked: root.toggleListActive(wlRow.modelData.id, !wlRow.modelData.active)
                    }
                  }

                  Text {
                    visible: !wlRow.modelData.builtin
                    text: "✕"
                    color: "#e5594c"
                    font.family: root.uiFont
                    font.pixelSize: Commons.Style.font.caption
                    font.bold: true
                    MouseArea {
                      anchors.fill: parent
                      cursorShape: Qt.PointingHandCursor
                      onClicked: root.deleteCustomList(wlRow.modelData.id)
                    }
                  }
                }
              }
            }

            // Import Weekly List
            Text {
              text: "Import Weekly School List (Plain Text or JSON)"
              color: root.mutedColor
              font.family: root.uiFont
              font.pixelSize: Commons.Style.font.caption
              font.bold: true
            }

            RowLayout {
              width: parent.width
              spacing: Commons.Style.space(6)

              Rectangle {
                Layout.fillWidth: true
                height: Commons.Style.space(28)
                radius: Commons.Style.space(5)
                color: root.surfaceColor
                border.color: root.borderCol
                border.width: 1
                TextInput {
                  id: listNameInput
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(8)
                  verticalAlignment: TextInput.AlignVCenter
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                }
                Text {
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(8)
                  verticalAlignment: Text.AlignVCenter
                  text: "List name (e.g. Week 12)"
                  color: root.mutedColor
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  visible: listNameInput.text.length === 0
                }
              }

              Rectangle {
                width: Commons.Style.space(70)
                height: Commons.Style.space(28)
                radius: Commons.Style.space(5)
                color: root.surfaceColor
                border.color: root.borderCol
                border.width: 1
                TextInput {
                  id: listWeekInput
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(6)
                  verticalAlignment: TextInput.AlignVCenter
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                }
                Text {
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(6)
                  verticalAlignment: Text.AlignVCenter
                  text: "Week"
                  color: root.mutedColor
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  visible: listWeekInput.text.length === 0
                }
              }

              Rectangle {
                width: Commons.Style.space(56)
                height: Commons.Style.space(28)
                radius: Commons.Style.space(5)
                color: root.surfaceColor
                border.color: root.borderCol
                border.width: 1
                TextInput {
                  id: listGradeInput
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(6)
                  verticalAlignment: TextInput.AlignVCenter
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                }
                Text {
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(6)
                  verticalAlignment: Text.AlignVCenter
                  text: "Grade"
                  color: root.mutedColor
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  visible: listGradeInput.text.length === 0
                }
              }
            }

            Rectangle {
              width: parent.width
              height: Commons.Style.space(66)
              radius: Commons.Style.space(6)
              color: root.surfaceColor
              border.color: root.borderCol
              border.width: 1
              clip: true

              TextEdit {
                id: listContentInput
                anchors.fill: parent
                anchors.margins: Commons.Style.space(6)
                color: root.fg
                font.family: root.uiFont
                font.pixelSize: Commons.Style.font.caption
                wrapMode: TextEdit.Wrap
              }
              Text {
                anchors.fill: parent
                anchors.margins: Commons.Style.space(6)
                text: root.importFormat === "text"
                  ? "Paste words (one per line, optional: word | example sentence)"
                  : "Paste JSON array: [\"friend\", {\"word\":\"apple\",\"sentence\":\"...\"}]"
                color: root.mutedColor
                font.family: root.uiFont
                font.pixelSize: Commons.Style.font.caption
                wrapMode: Text.WordWrap
                visible: listContentInput.text.length === 0
              }
            }

            RowLayout {
              width: parent.width
              spacing: Commons.Style.space(6)

              Rectangle {
                width: Commons.Style.space(96)
                height: Commons.Style.space(28)
                radius: Commons.Style.space(5)
                color: root.subtleBg
                border.color: root.borderCol
                border.width: 1
                Text {
                  anchors.centerIn: parent
                  text: "Format: " + root.importFormat.toUpperCase()
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                }
                MouseArea {
                  anchors.fill: parent
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.importFormat = (root.importFormat === "text" ? "json" : "text")
                }
              }

              Item { Layout.fillWidth: true }

              Rectangle {
                width: Commons.Style.space(92)
                height: Commons.Style.space(28)
                radius: Commons.Style.space(5)
                color: root.accentColor
                Text {
                  anchors.centerIn: parent
                  text: "Import List"
                  color: root.ftPaper
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  font.bold: true
                }
                MouseArea {
                  anchors.fill: parent
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.submitImportList()
                }
              }
            }

            // Quick Settings & Parent PIN setup
            RowLayout {
              width: parent.width
              spacing: Commons.Style.space(6)

              Text {
                text: "Speed: " + Number(root.appSettings.speech_rate || 0.9).toFixed(1) + "x"
                color: root.fg
                font.family: root.uiFont
                font.pixelSize: Commons.Style.font.caption
              }
              Rectangle {
                width: Commons.Style.space(24); height: Commons.Style.space(24); radius: Commons.Style.space(4)
                color: root.subtleBg; border.color: root.borderCol; border.width: 1
                Text { anchors.centerIn: parent; text: "-"; color: root.fg }
                MouseArea { anchors.fill: parent; onClicked: root.patchSetting({ speech_rate: Math.max(0.6, Number(root.appSettings.speech_rate || 0.9) - 0.1) }) }
              }
              Rectangle {
                width: Commons.Style.space(24); height: Commons.Style.space(24); radius: Commons.Style.space(4)
                color: root.subtleBg; border.color: root.borderCol; border.width: 1
                Text { anchors.centerIn: parent; text: "+"; color: root.fg }
                MouseArea { anchors.fill: parent; onClicked: root.patchSetting({ speech_rate: Math.min(1.4, Number(root.appSettings.speech_rate || 0.9) + 0.1) }) }
              }

              Item { Layout.fillWidth: true }

              Rectangle {
                width: Commons.Style.space(100)
                height: Commons.Style.space(26)
                radius: Commons.Style.space(5)
                color: root.surfaceColor
                border.color: root.borderCol
                border.width: 1
                TextInput {
                  id: newPinInput
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(6)
                  verticalAlignment: TextInput.AlignVCenter
                  echoMode: TextInput.Password
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                }
                Text {
                  anchors.fill: parent
                  anchors.leftMargin: Commons.Style.space(6)
                  verticalAlignment: Text.AlignVCenter
                  text: root.pinConfigured ? "New PIN..." : "Set PIN..."
                  color: root.mutedColor
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                  visible: newPinInput.text.length === 0
                }
              }
              Rectangle {
                width: Commons.Style.space(64)
                height: Commons.Style.space(26)
                radius: Commons.Style.space(5)
                color: root.subtleBg
                border.color: root.borderCol
                border.width: 1
                Text {
                  anchors.centerIn: parent
                  text: "Save PIN"
                  color: root.fg
                  font.family: root.uiFont
                  font.pixelSize: Commons.Style.font.caption
                }
                MouseArea {
                  anchors.fill: parent
                  cursorShape: Qt.PointingHandCursor
                  onClicked: root.saveNewPin()
                }
              }
            }
          }

          Text {
            width: parent.width
            visible: root.parentMessage.length > 0
            text: root.parentMessage
            color: root.accentColor
            font.family: root.uiFont
            font.pixelSize: Commons.Style.font.caption
            wrapMode: Text.WordWrap
          }
        }
      }
    }
  }
}
