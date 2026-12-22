//! Multi-language UI localization (English, Russian, Japanese, Chinese, Korean).
//! Zero external crates; all strings are static and safe against missing keys.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Lang {
    #[default]
    En,
    Ru,
    Ja,
    Zh,
    Ko,
}

impl Lang {
    pub const ALL: [Self; 5] = [Self::En, Self::Ru, Self::Ja, Self::Zh, Self::Ko];

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Ru => "ru",
            Self::Ja => "ja",
            Self::Zh => "zh",
            Self::Ko => "ko",
        }
    }

    pub fn parse(raw: &str) -> Self {
        let s = raw.trim().to_ascii_lowercase();
        if s.starts_with("ru") {
            Self::Ru
        } else if s.starts_with("ja") || s.starts_with("jp") {
            Self::Ja
        } else if s.starts_with("zh") || s.starts_with("cn") {
            Self::Zh
        } else if s.starts_with("ko") || s.starts_with("kr") {
            Self::Ko
        } else {
            Self::En
        }
    }

    pub const fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Ru => "Русский",
            Self::Ja => "日本語",
            Self::Zh => "中文",
            Self::Ko => "한국어",
        }
    }
}

/// Translates a static English UI string into the selected language.
#[allow(clippy::too_many_lines)]
pub fn tr(lang: Lang, key: &'static str) -> &'static str {
    if lang == Lang::En {
        return key;
    }
    let idx = match lang {
        Lang::En => return key,
        Lang::Ru => 0,
        Lang::Ja => 1,
        Lang::Zh => 2,
        Lang::Ko => 3,
    };
    let row: [&'static str; 4] = match key {
        // Sidebar groups
        "Activity" => ["Активность", "アクティビティ", "活动", "활동"],
        "Watch" => ["Часы", "ウォッチ", "手表", "워치"],
        "Personalize" => ["Оформление", "カスタマイズ", "个性化", "개인화"],

        // Navigation items & page titles
        "Pulse" => ["Пульс", "パルス", "心率", "펄스"],
        "Heart rate" => ["Пульс", "心拍数", "心率", "심박수"],
        "Touch alerts" => ["Касания", "タッチ通知", "触碰提醒", "터치 알림"],
        "OSC output" => ["OSC-вывод", "OSC出力", "OSC 输出", "OSC 출력"],
        "History" => ["История", "履歴", "历史记录", "기록"],
        "Connection" => ["Подключение", "接続", "连接", "연결"],
        "Your watch" => ["Ваши часы", "ウォッチ接続", "我的手表", "내 워치"],
        "Watch connection" => ["Подключение часов", "ウォッチ接続", "手表连接", "워치 연결"],
        "Notifications" => ["Уведомления", "通知", "通知", "알림"],
        "Alerts & notifications" => ["Уведомления", "通知とアラート", "通知与提醒", "알림 및 경고"],
        "Health & alarms" => ["Здоровье", "ヘルスとアラーム", "健康与闹钟", "건강 및 알람"],
        "Audio & apps" => ["Аудио и аппы", "音楽とアプリ", "音乐与应用", "오디오 및 앱"],
        "Elbow tracker" => ["Трекер локтя", "エルボートラッカー", "肘部追踪", "팔꿈치 트래커"],
        "Screen Studio" => ["Студия экрана", "スクリーンスタジオ", "表盘工作室", "스크린 스튜디오"],
        "Watch faces" => ["Циферблаты", "ウォッチフェイス", "表盘管理", "워치 페이스"],

        // Page hints
        "Manage the connection and troubleshoot pairing." => [
            "Управление подключением и восстановление пары Bluetooth.",
            "接続の管理とペアリングの問題解決。",
            "管理连接并排查蓝牙配对问题。",
            "연결을 관리하고 페어링 문제를 해결합니다.",
        ],
        "Messages, weather and controls for your PC." => [
            "Уведомления, погода и управление с часов.",
            "通知、天気、PC操作の連携。",
            "消息推送、天气与电脑控制。",
            "알림, 날씨 및 PC 제어 기능.",
        ],
        "Your activity, heart rate monitoring and alarms." => [
            "Активность, мониторинг пульса и будильники.",
            "アクティビティ、心拍モニタリング、アラーム。",
            "活动数据、心率监测与闹钟设置。",
            "활동량, 심박 모니터링 및 알람.",
        ],
        "Manage music, applications and your Huawei ID." => [
            "Музыка, приложения на часах и Huawei ID.",
            "音楽、アプリ、Huawei ID の管理。",
            "管理手表音乐、应用和华为账号 ID。",
            "음악, 앱 및 Huawei ID 관리.",
        ],
        "Virtual SteamVR tracker between your wrist and elbow for VRChat." => [
            "Виртуальный SteamVR-трекер между запястьем и локтем.",
            "手首と肘の間に配置する SteamVR 仮想トラッカー。",
            "位于手腕与手肘之间的 SteamVR 虚拟追踪器。",
            "손목과 팔꿈치 사이의 SteamVR 가상 트래커.",
        ],
        "Design a photo or video background and set its layout." => [
            "Создайте фото- или видео-циферблат и настройте макет.",
            "写真や動画の背景とレイアウトを作成します。",
            "设计照片或视频表盘并调整布局。",
            "사진 또는 동영상 배경과 레이아웃을 꾸밉니다.",
        ],
        "Organize gallery slots and installed watch faces." => [
            "Управление слотами галереи и установленными циферблатами.",
            "ギャラリースロットと文字盤を整理します。",
            "管理相册槽位与已安装的表盘。",
            "갤러리 슬롯과 설치된 워치 페이스를 관리합니다.",
        ],

        // Top bar & Options menu
        "Options" => ["Опции", "オプション", "选项", "옵션"],
        "Appearance" => ["Оформление", "外観", "外观", "외관"],
        "Language" => ["Язык", "言語", "语言", "언어"],
        "Start with Windows" => ["Запуск с Windows", "Windows 起動時に開始", "随 Windows 启动", "Windows 시작 시 실행"],
        "Simulate startup" => ["Имитация автозапуска", "起動シミュレーション", "模拟开机启动", "시작 시뮬레이션"],
        "Updates" => ["Обновления", "アップデート", "更新", "업데이트"],
        "GitHub" => ["GitHub", "GitHub", "GitHub", "GitHub"],
        "Open data folder" => ["Папка данных", "データフォルダを開く", "打开数据文件夹", "데이터 폴더 열기"],
        "Data · kept in memory" => ["Данные · только в памяти", "データ · メモリ内のみ", "数据 · 仅存于内存", "데이터 · 메모리 유지"],
        "Quit Pulse" => ["Выйти из Pulse", "Pulse を終了", "退出 Pulse", "Pulse 종료"],
        "Quit simulation" => ["Закрыть демо", "デモを終了", "退出模拟", "시뮬레이션 종료"],
        "Open Nyades Pulse" => ["Открыть Nyades Pulse", "Nyades Pulse を開く", "打开 Nyades Pulse", "Nyades Pulse 열기"],
        "Open Pulse simulation" => ["Открыть демо Pulse", "Pulse デモを開く", "打开 Pulse 模拟", "Pulse 시뮬레이션 열기"],
        "Quit" => ["Выход", "終了", "退出", "종료"],

        // Audio tooltips & statuses
        "Sound to watch" => ["Звук на часы", "ウォッチへ音声出力", "音频输出到手表", "워치로 소리 출력"],
        "Watch microphone" => ["Микрофон часов", "ウォッチのマイク", "手表麦克风", "워치 마이크"],
        "Updating..." => ["Обновление…", "更新中…", "更新中…", "업데이트 중…"],

        // Sidebar watch statuses
        "Connected" => ["Подключены", "接続済み", "已连接", "연결됨"],
        "Offline" => ["Не в сети", "オフライン", "离线", "오프라인"],
        "Connecting" => ["Подключение…", "接続中…", "连接中…", "연결 중…"],
        "Live HR off" => ["Живой пульс выкл.", "ライブ心拍オフ", "实时心率已关", "실시간 심박 꺼짐"],
        "Off wrist" => ["Сняты с руки", "未装着", "未佩戴", "미착용"],
        "Live paused" => ["Пульс на паузе", "一時停止中", "实时心率暂停", "실시간 일시정지"],
        "No reading" => ["Нет данных", "計測待ち", "暂无读数", "측정값 없음"],
        "Watch connected  ›" => ["Часы подключены  ›", "ウォッチ接続済み  ›", "手表已连接  ›", "워치 연결됨  ›"],
        "Watch offline  ›" => ["Часы не в сети  ›", "ウォッチ未接続  ›", "手表离线  ›", "워치 오프라인  ›"],
        "Watch details" => ["О часах", "ウォッチ詳細", "手表详情", "워치 상세"],
        "View watch details" => ["Подробнее о часах", "ウォッチ詳細を見る", "查看手表详情", "워치 상세 보기"],
        "View history" => ["Открыть историю", "履歴を見る", "查看历史", "기록 보기"],

        // Updates popup
        "Check for stable updates" => ["Проверка обновлений", "安定版アップデートを確認", "检查稳定版更新", "안정 버전 업데이트 확인"],
        "Checking GitHub Releases…" => ["Проверка GitHub Releases…", "GitHub Releases を確認中…", "正在检查 GitHub Releases…", "GitHub Releases 확인 중…"],
        "Contacting api.github.com over HTTPS." => [
            "Подключение к api.github.com по HTTPS.",
            "HTTPS で api.github.com に接続しています。",
            "正在通过 HTTPS 连接 api.github.com。",
            "HTTPS로 api.github.com에 연결 중입니다.",
        ],
        "Nyades Pulse is up to date" => ["Установлена последняя версия", "最新バージョンです", "已是最新版本", "최신 버전입니다"],
        "Could not install update" => ["Не удалось установить обновление", "アップデートをインストールできません", "无法安装更新", "업데이트를 설치할 수 없습니다"],
        "Update check failed" => ["Ошибка проверки обновлений", "アップデート確認に失敗しました", "检查更新失败", "업데이트 확인 실패"],
        "Check for updates" => ["Проверить обновления", "アップデートを確認", "检查更新", "업데이트 확인"],
        "Check again" => ["Проверить снова", "再確認", "重新检查", "다시 확인"],
        "Working…" => ["Проверка…", "処理中…", "处理中…", "확인 중…"],
        "Checking…" => ["Проверка…", "確認中…", "检查中…", "확인 중…"],
        "Installing…" => ["Установка…", "インストール中…", "安装中…", "설치 중…"],
        "Saving settings and handing off to the verified update helper." => [
            "Сохраняем настройки и передаём управление проверенному установщику.",
            "設定を保存し、検証済みアップデータへ引き継いでいます。",
            "正在保存设置并移交给已验证的更新助手。",
            "설정을 저장하고 검증된 업데이터로 전환하는 중입니다.",
        ],
        "Verified by GitHub SHA-256 digest · atomic swap with rollback." => [
            "Проверка SHA-256 GitHub · атомарная замена с откатом.",
            "GitHub SHA-256 検証済み · 自動ロールバック対応。",
            "GitHub SHA-256 校验 · 原子替换与自动回滚。",
            "GitHub SHA-256 검증 · 자동 롤백 지원.",
        ],
        "GitHub repository ↗" => ["Репозиторий GitHub ↗", "GitHub リポジトリ ↗", "GitHub 仓库 ↗", "GitHub 저장소 ↗"],
        "Releases page ↗" => ["Страница релизов ↗", "リリース一覧 ↗", "发布页面 ↗", "릴리스 페이지 ↗"],

        // Appearance & Themes
        "Done" => ["Готово", "完了", "完成", "완료"],
        "Themes" => ["Темы", "テーマ", "主题预设", "테마"],
        "Dark" => ["Тёмная", "ダーク", "深色", "다크"],
        "Light" => ["Светлая", "ライト", "浅色", "라이트"],
        "Violet" => ["Фиолет", "バイオレット", "紫罗兰", "바이올렛"],
        "Rose" => ["Роза", "ローズ", "玫瑰", "로즈"],
        "Ocean" => ["Океан", "オーシャン", "海洋", "오션"],
        "Forest" => ["Лес", "フォレスト", "森林", "포레스트"],
        "Custom" => ["Своя", "カスタム", "自定义", "사용자 지정"],
        "Custom colors" => ["Свои цвета", "カスタムカラー", "自定义颜色", "사용자 색상"],
        "Copy preset" => ["Взять из темы", "テーマを複製", "复制当前主题", "프리셋 복사"],
        "BG" => ["Фон", "背景", "背景", "배경"],
        "Background" => ["Фон", "背景", "背景", "배경"],
        "Panel" => ["Панель", "パネル", "面板", "패널"],
        "Text" => ["Текст", "文字", "文字", "텍스트"],
        "Accent" => ["Акцент", "強調色", "强调色", "강조색"],
        "Tint" => ["Акцент", "強調色", "强调色", "강조색"],
        "Accent hue" => ["Оттенок акцента", "アクセント色相", "强调色调", "강조 색조"],
        "Hue shift" => ["Сдвиг оттенка", "色相シフト", "色相偏移", "색조 이동"],
        "Reset hue" => ["Сброс", "リセット", "重置", "초기화"],
        "Glass & effects" => ["Стекло и эффекты", "ガラスと効果", "玻璃与动效", "유리 및 효과"],
        "Reduce transparency" => ["Без прозрачности", "透明度を下げる", "降低透明度", "투명도 줄이기"],
        "Reduce motion" => ["Меньше анимации", "視差効果を減らす", "减弱动态效果", "동작 줄이기"],
        "Reduce motion · Windows" => ["Меньше анимации · Windows", "視差効果を減らす · Windows", "减弱动态效果 · Windows", "동작 줄이기 · Windows"],
        "Background opacity" => ["Плотность фона", "背景の不透明度", "背景不透明度", "배경 불투명도"],
        "Background blur" => ["Размытие фона", "背景のぼかし", "背景模糊", "배경 흐림"],
        "Reset appearance" => ["Сбросить вид", "外観をリセット", "重置外观", "외관 초기화"],
        "Undo" => ["Отмена", "元に戻す", "撤销", "되돌리기"],
        "Back" => ["Назад", "戻る", "返回", "뒤로"],
        "Windows high contrast. Effects are paused." => [
            "Включена высокая контрастность Windows. Эффекты на паузе.",
            "Windows ハイコントラスト有効。効果は停止中です。",
            "已启用 Windows 高对比度，效果已暂停。",
            "Windows 고대비 모드입니다. 효과가 일시 중지되었습니다.",
        ],
        "Transparency is turned off in Windows." => [
            "Прозрачность отключена в настройках Windows.",
            "Windows で透明効果がオフになっています。",
            "Windows 中已关闭透明效果。",
            "Windows에서 투명 효과가 꺼져 있습니다.",
        ],
        "Glass unavailable. Your choices are saved." => [
            "Эффект стекла недоступен. Настройки сохранены.",
            "ガラス効果は利用できません。設定は保存済みです。",
            "玻璃效果不可用，您的设置已保存。",
            "유리 효과를 사용할 수 없습니다. 설정은 저장됩니다.",
        ],
        "Turn off Reduce transparency to adjust blur." => [
            "Выключите «Без прозрачности», чтобы настроить размытие.",
            "ぼかしを調整するには「透明度を下げる」をオフにしてください。",
            "关闭“降低透明度”以调整背景模糊。",
            "흐림을 조절하려면 투명도 줄이기를 끄세요.",
        ],
        "Lower opacity to see blur behind the window." => [
            "Уменьшите плотность фона, чтобы увидеть размытие.",
            "不透明度を下げると背後のぼかしが見えます。",
            "降低背景不透明度以显示窗口后的模糊效果。",
            "불투명도를 낮추면 창 뒤의 흐림 효과가 보입니다.",
        ],
        "Window content behind Pulse stays sharp." => [
            "Окна позади Pulse остаются чёткими.",
            "背後のウィンドウは鮮明に表示されます。",
            "Pulse 后方的窗口内容保持清晰。",
            "Pulse 뒤의 창 내용이 선명하게 유지됩니다.",
        ],
        "No fill. Only the background is blurred." => [
            "Без заливки — размывается только фон позади окна.",
            "塗りなし。背後のぼかしのみ適用されます。",
            "无背景填充，仅对后方进行模糊。",
            "배경 채우기 없이 뒤쪽만 흐리게 표시합니다.",
        ],
        "Blur softens other windows, not Pulse controls." => [
            "Размытие смягчает фон за окном, а не интерфейс Pulse.",
            "ぼかしは背後のウィンドウにのみ適用されます。",
            "模糊仅柔化后方窗口，不影响 Pulse 控件。",
            "흐림은 Pulse UI가 아닌 뒤쪽 창에만 적용됩니다.",
        ],

        // Pulse / Heart Rate & Timeline
        "Interval…" => ["Интервал…", "間隔…", "间隔…", "간격…"],
        "Live HR from watch" => ["Живой пульс с часов", "ウォッチから心拍受信", "手表实时心率", "워치 실시간 심박"],
        "Live reading" => ["Текущий пульс", "リアルタイム計測", "实时读数", "실시간 측정"],
        "Last saved reading" => ["Последнее сохранение", "最後に保存した値", "上次保存的读数", "마지막 저장 값"],
        "Live on this PC" => ["В реальном времени", "リアルタイム受信中", "本机实时监测", "실시간 수신 중"],
        "Live HR" => ["Живой пульс", "ライブ心拍", "实时心率", "실시간"],
        "From RR" => ["Из RR", "RRから算出", "RR 推导", "RR 기반"],
        "No request" => ["Без запроса", "自動受信", "被动接收", "자동 수신"],
        "Interval" => ["Интервал", "間隔計測", "定时测量", "간격 측정"],
        "Watch history" => ["История часов", "ウォッチ履歴", "手表历史", "워치 기록"],
        "Measured" => ["Измерено", "計測", "测量", "측정"],
        "Received" => ["Получено", "受信", "接收", "수신"],
        "Pinned" => ["Закреплено", "固定中", "已固定", "고정됨"],
        "Selected" => ["Выбрано", "選択中", "已选", "선택됨"],
        "30 s average" => ["Среднее за 30 с", "30秒平均", "30 秒平均", "30초 평균"],
        "Range" => ["Диапазон", "範囲", "范围", "범위"],
        "Blood oxygen" => ["Кислород (SpO2)", "血中酸素", "血氧", "혈중 산소"],
        "The graph starts with the next reading." => [
            "График начнётся со следующего измерения.",
            "次の計測からグラフが表示されます。",
            "收到下一次心率读数后开始绘制图表。",
            "다음 측정값부터 그래프가 표시됩니다.",
        ],
        "These readings are saved on this PC." => [
            "Эти измерения сохранены на этом ПК.",
            "これらの計測データはこの PC に保存されています。",
            "这些读数保存在本机上。",
            "이 측정값은 이 PC에 저장됩니다.",
        ],
        "No live requests from Pulse. Incoming readings stay in local history." => [
            "Живые запросы выключены. Входящие данные сохраняются в историю.",
            "ライブ要求はオフです。受信データはローカル履歴に保存されます。",
            "未主动请求实时心率，收到的数据仍会保存在本地历史中。",
            "실시간 요청이 꺼져 있습니다. 수신된 데이터는 기록에 저장됩니다.",
        ],
        "Stopping live HR" => ["Остановка живого пульса", "ライブ心拍を停止中", "正在停止实时心率", "실시간 심박 중지 중"],
        "Asking the watch to end the stream." => [
            "Отправляем часам команду остановки потока.",
            "ウォッチへ停止要求を送信しています。",
            "正在请求手表停止心率推送。",
            "워치에 스트림 종료를 요청하고 있습니다.",
        ],
        "Waiting for a new reading" => ["Ожидание нового значения", "新しい計測値を待機中", "等待新的心率读数", "새 측정값 대기 중"],
        "Saved values are not current measurements." => [
            "Сохранённые значения не являются текущими.",
            "保存済みの値は現在の計測ではありません。",
            "已保存的数值并非当前实时测量。",
            "저장된 값은 현재 실시간 측정값이 아닙니다.",
        ],

        // Connection page & phases
        "Watch D3 is offline" => ["Watch D3 не в сети", "Watch D3 オフライン", "Watch D3 离线", "Watch D3 오프라인"],
        "Connecting to Watch D3" => ["Подключение к Watch D3", "Watch D3 に接続中", "正在连接 Watch D3", "Watch D3 연결 중"],
        "Pairing with Windows" => ["Сопряжение с Windows", "Windows とペアリング中", "正在与 Windows 配对", "Windows와 페어링 중"],
        "Confirm on Watch D3" => ["Подтвердите на Watch D3", "Watch D3 で確認", "请在 Watch D3 上确认", "Watch D3에서 확인"],
        "No reply from Watch D3" => ["Нет ответа от Watch D3", "Watch D3 から応答なし", "Watch D3 无响应", "Watch D3 응답 없음"],
        "Couldn’t reach Watch D3" => ["Нет связи с Watch D3", "Watch D3 に接続できません", "无法连接 Watch D3", "Watch D3에 연결할 수 없음"],
        "Pair Watch D3 with Pulse" => ["Привязать Watch D3 к Pulse", "Watch D3 を Pulse にペアリング", "将 Watch D3 与 Pulse 配对", "Watch D3를 Pulse와 페어링"],
        "Windows couldn’t pair" => ["Сбой сопряжения Windows", "Windows ペアリング失敗", "Windows 配对失败", "Windows 페어링 실패"],
        "Watch D3 connected" => ["Watch D3 подключены", "Watch D3 接続済み", "Watch D3 已连接", "Watch D3 연결됨"],
        "Add your D3 in Windows" => ["Добавьте D3 в Windows", "Windows に D3 を追加", "在 Windows 中添加 D3", "Windows에 D3 추가"],
        "Add your Huawei ID" => ["Добавьте Huawei ID", "Huawei ID を追加", "添加华为账号 ID", "Huawei ID 추가"],
        "The Huawei ID doesn’t match" => ["Huawei ID не совпадает", "Huawei ID が一致しません", "华为账号 ID 不匹配", "Huawei ID가 일치하지 않음"],
        "Finish setup on Watch D3" => ["Завершите настройку часов", "Watch D3 の初期設定を完了", "请在 Watch D3 上完成设置", "Watch D3 설정 완료 필요"],
        "Unlock Watch D3" => ["Разблокируйте Watch D3", "Watch D3 のロックを解除", "请解锁 Watch D3", "Watch D3 잠금 해제"],
        "Check your Pulse session" => ["Проверьте сессию Pulse", "Pulse セッションを確認", "检查 Pulse 会话", "Pulse 세션 확인"],
        "Couldn’t verify Watch D3" => ["Не удалось проверить Watch D3", "Watch D3 を認証できません", "无法验证 Watch D3", "Watch D3 인증 실패"],
        "Cancelling…" => ["Отмена…", "キャンセル中…", "正在取消…", "취소 중…"],
        "Keep your watch nearby with Bluetooth on." => [
            "Держите часы рядом с включённым Bluetooth.",
            "Bluetooth をオンにしてウォッチを近くに置いてください。",
            "请开启蓝牙并将手表放在电脑附近。",
            "블루투스를 켜고 워치를 PC 가까이에 두세요.",
        ],
        "Checking the connection. No action needed yet." => [
            "Проверка подключения. Пока ничего нажимать не нужно.",
            "接続を確認しています。しばらくお待ちください。",
            "正在检查连接，暂无需操作。",
            "연결을 확인 중입니다. 잠시 기다려 주세요.",
        ],
        "Bring your watch closer, or use Repair Bluetooth if Windows keeps flashing." => [
            "Поднесите часы ближе или нажмите «Починить Bluetooth» при сбое ключей.",
            "ウォッチを近づけるか、問題が続く場合は Bluetooth 修復をお試しください。",
            "请将手表靠近电脑，如持续异常请使用“修复蓝牙”。",
            "워치를 가까이 두거나 문제가 계속되면 블루투스 복구를 눌러 주세요.",
        ],
        "Pulse receives watch data over Bluetooth." => [
            "Pulse получает данные с часов по Bluetooth.",
            "Pulse は Bluetooth 経由でウォッチデータを受信します。",
            "Pulse 正在通过蓝牙接收手表数据。",
            "Pulse가 블루투스로 워치 데이터를 수신 중입니다.",
        ],
        "No Pulse request was sent. Unlock the D3 and check Bluetooth on both devices." => [
            "Запрос не отправлен. Разблокируйте часы и проверьте Bluetooth на ПК и часах.",
            "要求は送信されていません。D3 のロックを解除し Bluetooth を確認してください。",
            "未发送请求。请解锁手表并检查双端蓝牙状态。",
            "요청이 전송되지 않았습니다. 워치 잠금을 해제하고 블루투스를 확인하세요.",
        ],
        "Choose Add device, then Bluetooth and Watch D3. Return here when paired." => [
            "Откройте «Добавить устройство» → Bluetooth → Watch D3, затем вернитесь сюда.",
            "「デバイスの追加」→ Bluetooth → Watch D3 を選び、完了後に戻ってください。",
            "选择“添加设备”→ 蓝牙 → Watch D3，配对完成后返回此处。",
            "장치 추가 → 블루투스 → Watch D3를 선택한 뒤 돌아오세요.",
        ],
        "Connect watch" => ["Подключить", "ウォッチ接続", "连接手表", "워치 연결"],
        "Pair watch" => ["Сопрячь часы", "ペアリング", "配对手表", "페어링"],
        "Repair Bluetooth" => ["Починить Bluetooth", "Bluetooth 修復", "修复蓝牙", "블루투스 복구"],
        "Reconnect" => ["Переподключить", "再接続", "重新连接", "다시 연결"],
        "Disconnect" => ["Отключить", "切断", "断开连接", "연결 해제"],
        "Cancel" => ["Отмена", "キャンセル", "取消", "취소"],
        "Open Bluetooth" => ["Настройки Bluetooth", "Bluetooth 設定", "打开蓝牙设置", "블루투스 설정"],
        "I added my watch" => ["Я добавил часы", "追加しました", "我已添加手表", "워치를 추가했습니다"],
        "Sync time" => ["Синхр. время", "時刻同期", "同步时间", "시간 동기화"],
        "Find watch" => ["Найти часы", "ウォッチを探す", "查找手表", "워치 찾기"],
        "Stop ring" => ["Остановить", "鳴動停止", "停止响铃", "울림 중지"],
        "Reset stats" => ["Сброс стат.", "統計リセット", "重置统计", "통계 초기화"],
        "Retry connection" => ["Повторить", "再試行", "重试连接", "다시 시도"],
        "Retry confirmation" => ["Повторить", "再確認", "重试确认", "다시 확인"],
        "Open Huawei ID" => ["Открыть Huawei ID", "Huawei ID を開く", "打开华为 ID", "Huawei ID 열기"],
        "Connection details" => ["Подробности подключения", "接続の詳細", "连接详情", "연결 세부 정보"],
        "No prompt on your watch?" => ["Нет запроса на часах?", "ウォッチに表示されませんか？", "手表未弹出提示？", "워치에 알림이 없나요?"],
        "Your saved pairing won’t be removed." => [
            "Сохранённая пара не будет удалена.",
            "保存済みのペアリングは削除されません。",
            "已保存的配对信息不会被删除。",
            "저장된 페어링은 삭제되지 않습니다.",
        ],
        "Save the numeric ID used on your D3, then return to Connection." => [
            "Сохраните числовой ID с часов D3 и вернитесь в «Подключение».",
            "D3 で使用している数値 ID を保存し、接続画面へ戻ってください。",
            "请保存手表 D3 使用的数字 ID，然后返回“连接”。",
            "D3에서 사용하는 숫자 ID를 저장한 뒤 연결 화면으로 돌아오세요.",
        ],
        "Use the ID for the account on your D3. Pulse won’t switch accounts." => [
            "Укажите ID аккаунта, к которому привязаны D3. Pulse не меняет аккаунт.",
            "D3 に登録されているアカウントの ID を入力してください。",
            "请输入 D3 当前绑定账号的 ID，Pulse 不会切换账号。",
            "D3에 연결된 계정의 ID를 입력하세요. Pulse는 계정을 전환하지 않습니다.",
        ],
        "Finish setup in Huawei Health and on the watch, then reconnect." => [
            "Завершите настройку в Huawei Health и на часах, затем переподключитесь.",
            "Huawei Health とウォッチで初期設定を完了し、再接続してください。",
            "请先在华为运动健康和手表上完成初始化设置，然后再重新连接。",
            "Huawei Health와 워치에서 초기 설정을 마친 뒤 다시 연결하세요.",
        ],
        "Unlock your watch, keep it near the PC and try again." => [
            "Разблокируйте часы, держите их рядом с ПК и попробуйте снова.",
            "ウォッチのロックを解除して PC の近くに置き、再試行してください。",
            "请解锁手表，将其放在电脑附近后重试。",
            "워치 잠금을 해제하고 PC 가까이에 둔 뒤 다시 시도하세요.",
        ],
        "Check Connection details. Pulse kept your Windows pairing." => [
            "Проверьте подробности подключения. Пара Windows сохранена.",
            "接続の詳細を確認してください。Windows のペアリングは保持されています。",
            "请查看连接详情，Pulse 保留了您的 Windows 配对。",
            "연결 세부 정보를 확인하세요. Windows 페어링은 유지됩니다.",
        ],
        "Check Connection details and retry. Pulse didn’t reset your watch." => [
            "Проверьте подробности и повторите. Часы не сбрасывались.",
            "接続の詳細を確認して再試行してください。ウォッチは初期化されません。",
            "请查看连接详情并重试，Pulse 不会重置您的手表。",
            "연결 세부 정보를 확인하고 다시 시도하세요. 워치는 초기화되지 않습니다.",
        ],
        "Check Windows for a Bluetooth prompt. Pulse hasn’t sent a watch request yet." => [
            "Проверьте уведомление Bluetooth в Windows. Запрос на часы ещё не отправлен.",
            "Windows の Bluetooth 通知を確認してください。ウォッチへの要求はまだ送信されていません。",
            "请查看 Windows 蓝牙配对弹窗，Pulse 尚未向手表发送请求。",
            "Windows 블루투스 알림을 확인하세요. 워치 요청은 아직 전송되지 않았습니다.",
        ],
        "Pulse sent a request. Unlock your D3 and tap the checkmark within 60 seconds." => [
            "Запрос отправлен. Разблокируйте Watch D3 и нажмите галочку в течение 60 с.",
            "要求を送信しました。60 秒以内に Watch D3 のロックを解除してチェックをタップしてください。",
            "已发送请求。请在 60 秒内解锁 Watch D3 并点击对勾确认。",
            "요청을 보냈습니다. 60초 안에 Watch D3 잠금을 해제하고 체크를 눌러 주세요.",
        ],
        "No reply in 60 seconds. Pulse kept your Windows pairing. Unlock your D3 and retry." => [
            "Нет ответа за 60 с. Пара Windows сохранена — разблокируйте D3 и повторите.",
            "60 秒以内に応答がありませんでした。D3 のロックを解除して再試行してください。",
            "60 秒内未收到回应。Windows 配对已保留，请解锁手表后重试。",
            "60초 동안 응답이 없습니다. D3 잠금을 해제하고 다시 시도하세요.",
        ],
        "Unlock your watch, then choose Pair watch to allow Pulse to connect." => [
            "Разблокируйте часы и нажмите «Сопрячь часы», чтобы разрешить подключение.",
            "ウォッチのロックを解除し、「ペアリング」を選んで接続を許可してください。",
            "请解锁手表，然后点击“配对手表”以允许 Pulse 连接。",
            "워치 잠금을 해제한 뒤 ‘페어링’을 눌러 Pulse 연결을 허용하세요.",
        ],

        // 5-stage visual connection pipeline
        "In progress…" => ["Выполняется…", "進行中…", "进行中…", "진행 중…"],
        "Attention" => ["Нужно действие", "要確認", "需处理", "확인 필요"],
        "Waiting" => ["Ожидание", "待機中", "等待中", "대기 중"],
        "Find Watch D3" => ["Поиск Watch D3", "Watch D3 を検索", "查找 Watch D3", "Watch D3 찾기"],
        "Windows Bluetooth" => ["Bluetooth в Windows", "Windows Bluetooth", "Windows 蓝牙配对", "Windows 블루투스"],
        "Watch RFCOMM link" => ["Канал RFCOMM с часами", "ウォッチ RFCOMM 接続", "手表 RFCOMM 通道", "워치 RFCOMM 연결"],
        "Watch D3 confirmation" => ["Подтверждение на Watch D3", "Watch D3 で認証確認", "Watch D3 会话确认", "Watch D3 세션 확인"],
        "Sync & ready" => ["Синхронизация и готовность", "同期して準備完了", "同步数据并就绪", "동기화 및 준비 완료"],
        "Simulation preview — no Bluetooth actions are sent." => [
            "Режим предпросмотра — команды Bluetooth не отправляются.",
            "シミュレーション表示 — Bluetooth 通信は行われません。",
            "模拟预览模式 — 不会发送真实蓝牙请求。",
            "시뮬레이션 미리보기 — 블루투스 요청은 전송되지 않습니다.",
        ],
        "Watch D3 found in Windows Bluetooth." => [
            "Часы Watch D3 найдены в Bluetooth Windows.",
            "Windows の Bluetooth で Watch D3 が見つかりました。",
            "已在 Windows 蓝牙设备中找到 Watch D3。",
            "Windows 블루투스에서 Watch D3를 찾았습니다.",
        ],
        "Not found in Windows. Open Bluetooth and add Watch D3." => [
            "Не найдены в Windows. Откройте Bluetooth и добавьте Watch D3.",
            "Windows に登録されていません。Bluetooth 設定から Watch D3 を追加してください。",
            "在 Windows 中未找到手表。请打开蓝牙设置添加 Watch D3。",
            "Windows에서 찾을 수 없습니다. 블루투스 설정에서 Watch D3를 추가하세요.",
        ],
        "Locate Watch D3 in Windows Bluetooth devices." => [
            "Найти Watch D3 среди устройств Bluetooth Windows.",
            "Windows の Bluetooth デバイスから Watch D3 を検出します。",
            "在 Windows 蓝牙设备列表中定位 Watch D3。",
            "Windows 블루투스 장치 목록에서 Watch D3를 찾습니다.",
        ],
        "Windows pairing confirmed with link key." => [
            "Сопряжение Windows подтверждено ключом шифрования.",
            "Windows ペアリングと暗号鍵を確認しました。",
            "已通过加密链路密钥确认 Windows 配对。",
            "암호화 링크 키로 Windows 페어링이 확인되었습니다.",
        ],
        "Confirm pairing in Windows or on Watch D3 if prompted." => [
            "Подтвердите сопряжение в Windows или на часах Watch D3, если появится запрос.",
            "通知が表示されたら Windows または Watch D3 でペアリングを許可してください。",
            "如弹出提示，请在 Windows 或 Watch D3 上确认配对。",
            "알림이 표시되면 Windows 또는 Watch D3에서 페어링을 승인하세요.",
        ],
        "Pairing failed or key missing. Use Repair Bluetooth or Open Bluetooth." => [
            "Сбой сопряжения или нет ключа. Нажмите «Починить Bluetooth» или откройте настройки.",
            "ペアリング失敗または鍵がありません。Bluetooth 修復または設定をお試しください。",
            "配对失败或缺少密钥。请点击“修复蓝牙”或打开蓝牙设置。",
            "페어링 실패 또는 키 누락. 블루투스 복구 또는 설정을 열어 보세요.",
        ],
        "Verify encrypted Classic Bluetooth link key with Windows." => [
            "Проверка шифрованного ключа Classic Bluetooth в Windows.",
            "Windows の暗号化 Classic Bluetooth リンク鍵を確認します。",
            "验证 Windows 的加密经典蓝牙链路密钥。",
            "Windows의 암호화된 Classic 블루투스 링크 키를 확인합니다.",
        ],
        "RFCOMM channel open." => [
            "Канал RFCOMM открыт.",
            "RFCOMM チャネルが開通しました。",
            "RFCOMM 通道已建立。",
            "RFCOMM 채널이 열렸습니다.",
        ],
        "Watch didn’t answer RFCOMM. Keep watch nearby or click Repair Bluetooth." => [
            "Часы не ответили по RFCOMM. Держите их рядом или нажмите «Починить Bluetooth».",
            "RFCOMM 応答がありません。ウォッチを近づけるか Bluetooth 修復を実行してください。",
            "手表未响应 RFCOMM。请将手表靠近电脑或点击“修复蓝牙”。",
            "워치가 RFCOMM에 응답하지 않습니다. 가까이 두거나 블루투스 복구를 눌러 주세요.",
        ],
        "Open the encrypted Bluetooth Classic channel to Watch D3." => [
            "Открытие защищённого канала Bluetooth Classic до Watch D3.",
            "Watch D3 への暗号化 Classic Bluetooth 通信路を開きます。",
            "建立到 Watch D3 的加密经典蓝牙通道。",
            "Watch D3와 암호화된 블루투스 Classic 채널을 엽니다.",
        ],
        "Watch D3 session authorized." => [
            "Сессия Watch D3 авторизована.",
            "Watch D3 セッションの認証が完了しました。",
            "Watch D3 会话已通过认证。",
            "Watch D3 세션이 인증되었습니다.",
        ],
        "Unlock Watch D3 and tap the checkmark within 60 seconds." => [
            "Разблокируйте Watch D3 и нажмите галочку в течение 60 секунд.",
            "60 秒以内に Watch D3 のロックを解除してチェックをタップしてください。",
            "请在 60 秒内解锁 Watch D3 并点击对勾确认。",
            "60초 이내에 Watch D3 잠금을 해제하고 체크 표시를 누르세요.",
        ],
        "Verify encrypted Pulse session and Huawei ID on Watch D3." => [
            "Проверка зашифрованной сессии Pulse и Huawei ID на Watch D3.",
            "Watch D3 の暗号化 Pulse セッションと Huawei ID を検証します。",
            "在 Watch D3 上验证加密 Pulse 会话与华为 ID。",
            "Watch D3에서 암호화된 Pulse 세션과 Huawei ID를 확인합니다.",
        ],
        "Connected and streaming watch telemetry." => [
            "Подключено, данные с часов обновляются.",
            "接続済み・ウォッチデータを受信中。",
            "已连接并同步手表状态数据。",
            "연결되어 워치 데이터를 수신 중입니다.",
        ],
        "Syncing watch data…" => [
            "Синхронизация данных часов…",
            "ウォッチデータを同期中…",
            "正在同步手表数据…",
            "워치 데이터 동기화 중…",
        ],
        "Load battery, health, alarms, watch faces, and notifications." => [
            "Загрузка заряда, пульса, будильников, циферблатов и уведомлений.",
            "バッテリー・健康データ・アラーム・文字盤・通知を読み込みます。",
            "加载电量、健康、闹钟、表盘与通知状态。",
            "배터리, 건강, 알람, 워치 페이스 및 알림을 불러옵니다.",
        ],

        // OSC Output page
        "OSC destination" => ["Адрес OSC", "OSC 送信先", "OSC 目标地址", "OSC 대상"],
        "Auto filters outputs when avatar parameters are known." => [
            "Режим Auto отправляет только известные параметры аватара.",
            "Auto はアバターで検出されたパラメータのみ送信します。",
            "自动模式仅发送已发现的虚拟形象参数。",
            "자동 모드는 감지된 아바타 파라미터만 전송합니다.",
        ],
        "All sends every enabled output." => [
            "Режим All отправляет все включённые параметры.",
            "All は有効な全パラメータを送信します。",
            "全部模式发送所有已启用的输出参数。",
            "전체 모드는 활성화된 모든 출력을 전송합니다.",
        ],
        "OSCQuery · On" => ["OSCQuery · Вкл", "OSCQuery · オン", "OSCQuery · 开", "OSCQuery · 켜짐"],
        "OSCQuery · Off" => ["OSCQuery · Выкл", "OSCQuery · オフ", "OSCQuery · 关", "OSCQuery · 꺼짐"],
        "Mode · Auto" => ["Режим · Авто", "モード · 自動", "模式 · 自动", "모드 · 자동"],
        "Mode · All" => ["Режим · Все", "モード · 全て", "模式 · 全部", "모드 · 전체"],
        "Save" => ["Сохранить", "保存", "保存", "저장"],
        "Norm max · BPM" => ["Макс. норма · BPM", "正規化上限 · BPM", "归一化上限 · BPM", "정규화 최대 · BPM"],
        "Smoothing" => ["Сглаживание", "スムージング", "平滑度", "스무딩"],
        "Chatbox · visible to others" => ["Чатбокс · виден другим", "チャットボックス · 公開中", "聊天框 · 对他人可见", "챗박스 · 타인에게 표시"],
        "Chatbox · Off" => ["Чатбокс · Выкл", "チャットボックス · オフ", "聊天框 · 关闭", "챗박스 · 꺼짐"],
        "Chatbox template" => ["Шаблон чатбокса", "チャットボックス書式", "聊天框模板", "챗박스 템플릿"],
        "VRChat open" => ["OSCQuery-хост подключён", "OSCQuery ホスト接続済み", "已检测到 OSCQuery 客户端", "OSCQuery 호스트 감지됨"],
        "VRChat not detected" => ["OSCQuery-хост не найден", "OSCQuery ホスト未検出", "未检测到 OSCQuery 客户端", "OSCQuery 호스트 미감지"],
        "Check destination" => ["Проверьте адрес", "送信先を確認", "请检查目标地址", "대상 주소 확인"],
        "Prev" => ["Назад", "前へ", "上一页", "이전"],
        "Next" => ["Далее", "次へ", "下一页", "다음"],
        "+ Add parameter" => ["+ Параметр", "+ パラメータ追加", "+ 添加参数", "+ 파라미터 추가"],
        "Enter a name" => ["Введите имя", "名前を入力", "输入名称", "이름 입력"],
        "Built-in" => ["Встроен.", "標準", "内置", "기본"],
        "On" => ["Вкл", "オン", "开", "켜짐"],
        "Off" => ["Выкл", "オフ", "关", "꺼짐"],
        "Remove" => ["Удалить", "削除", "删除", "삭제"],
        "Confirm" => ["Точно?", "確認", "确认", "확인"],
        "Blocked" => ["Конфликт", "競合", "冲突", "충돌"],
        "Sends the message above to OSC chatbox" => [
            "Отправляет текст выше в OSC-чатбокс",
            "上のメッセージを OSC チャットボックスへ送信",
            "将上方消息发送到 OSC 聊天框",
            "위 메시지를 OSC 챗박스로 전송",
        ],
        "Heart rate, average, connection and estimated beat" => [
            "Пульс, среднее, статус связи и расчётный удар",
            "心拍、平均、接続状態、推定ビート",
            "心率、平均值、连接状态和估算心跳",
            "심박수, 평균, 연결 상태 및 추정 박동",
        ],
        "NyadesCounter/HeartRateValue · normalized rate" => [
            "NyadesCounter/HeartRateValue · нормализованный пульс",
            "NyadesCounter/HeartRateValue · 正規化心拍",
            "NyadesCounter/HeartRateValue · 归一化心率",
            "NyadesCounter/HeartRateValue · 정규화 심박수",
        ],
        "HR, HRPercent, floatHR, connection, beat and battery" => [
            "HR, HRPercent, floatHR, связь, удар и заряд",
            "HR・HRPercent・floatHR・接続・ビート・電池",
            "HR、HRPercent、floatHR、连接、心跳与电量",
            "HR, HRPercent, floatHR, 연결, 박동 및 배터리",
        ],
        "Separate hundreds, tens and ones for a BPM counter" => [
            "Отдельные сотни, десятки и единицы для счётчика BPM",
            "BPM カウンター用の百・十・一の位",
            "用于 BPM 计数器的百位、十位、个位参数",
            "BPM 카운터용 백·십·일 자리 파라미터",
        ],

        // Touch alerts
        "Avatar" => ["Аватар", "アバター", "虚拟形象", "아바타"],
        "Front" => ["Спереди", "前面", "正面", "앞면"],
        "Back side" => ["Сзади", "背面", "背面", "뒷면"],
        "Input port" => ["Входной порт", "受信ポート", "输入端口", "입력 포트"],
        "Enable zone" => ["Включить зону", "ゾーンを有効化", "启用区域", "영역 활성화"],
        "VRChat Contact Receiver" => ["OSC Contact Receiver", "OSC Contact Receiver", "OSC 接触接收器", "OSC 접촉 리시버"],
        "Input level" => ["Уровень сигнала", "入力レベル", "输入强度", "입력 레벨"],
        "Simulate touch" => ["Тест касания", "タッチ模擬", "模拟触碰", "터치 시뮬레이션"],
        "Watch alerts" => ["Оповещения на часах", "ウォッチ通知", "手表提醒", "워치 알림"],
        "Applies to all enabled zones." => [
            "Применяется ко всем включённым зонам.",
            "有効な全ゾーンに適用されます。",
            "适用于所有已启用的区域。",
            "활성화된 모든 영역에 적용됩니다.",
        ],
        "On touch" => ["При касании", "接触時", "触碰时", "터치 시"],
        "On release" => ["При отпускании", "離した時", "松开时", "뗄 때"],
        "Both" => ["Оба", "両方", "两者", "모두"],
        "Threshold (%)" => ["Порог (%)", "しきい値 (%)", "阈值 (%)", "임계값 (%)"],
        "Min. hold (ms)" => ["Удержание (мс)", "最小保持 (ms)", "最短保持 (ms)", "최소 유지 (ms)"],
        "Cooldown (ms)" => ["Пауза (мс)", "クールダウン (ms)", "冷却 (ms)", "쿨다운 (ms)"],
        "Call pulse test" => ["Тест вибро-вызова", "着信バイブテスト", "来电震动测试", "전화 진동 테스트"],
        "Close" => ["Закрыть", "閉じる", "关闭", "닫기"],
        "Stop" => ["Стоп", "停止", "停止", "중지"],

        // Notifications page
        "Watch D3 connection" => ["Подключение Watch D3", "Watch D3 接続", "Watch D3 连接", "Watch D3 연결"],
        "Send a notification" => ["Отправить уведомление", "通知を送信", "发送通知", "알림 보내기"],
        "Send notification to watch" => ["Отправить на часы", "ウォッチへ送信", "发送到手表", "워치로 알림 전송"],
        "Choose an icon above. SMS shows a full banner." => [
            "Выберите иконку выше. SMS показывает полный баннер.",
            "上のアイコンを選択。SMS はフルバナー表示です。",
            "选择上方图标，SMS 将以完整横幅显示。",
            "위 아이콘을 선택하세요. SMS는 전체 배너로 표시됩니다.",
        ],
        "Test call vibration" => ["Тест вибро-вызова", "着信バイブをテスト", "测试来电震动", "전화 진동 테스트"],
        "Weather and 8-day forecast" => ["Погода и прогноз на 8 дней", "天気と8日間予報", "天气与8天预报", "날씨 및 8일 예보"],
        "Auto 30m" => ["Авто 30м", "自動 30分", "自动 30分", "자동 30분"],
        "Send live weather to watch" => ["Отправить погоду на часы", "現在の天気を送信", "发送实时天气到手表", "실시간 날씨 전송"],
        "Manual" => ["Вручную", "手動", "手动", "수동"],
        "Send manual weather" => ["Отправить вручную", "手動天気を送信", "发送手动天气", "수동 날씨 전송"],
        "PC and watch controls" => ["Управление ПК и часами", "PC とウォッチ連携", "电脑与手表控制", "PC 및 워치 제어"],
        "PC alerts" => ["Уведомл. ПК", "PC 通知", "电脑通知", "PC 알림"],
        "Media remote" => ["Пульт медиа", "メディア操作", "媒体遥控", "미디어 제어"],
        "Find this PC" => ["Найти этот ПК", "PC を探す", "查找电脑", "PC 찾기"],
        "Units · Metric" => ["Ед. · Метрич.", "単位 · メートル法", "单位 · 公制", "단위 · 미터법"],
        "Units · Imperial" => ["Ед. · Имперск.", "単位 · ヤード法", "单位 · 英制", "단위 · 야드법"],
        "Playing on this PC · synced to watch" => [
            "Воспроизводится на ПК · на часах",
            "PC で再生中 · ウォッチ同期",
            "电脑正在播放 · 已同步至手表",
            "PC 재생 중 · 워치 동기화",
        ],
        "Windows notifications on your watch" => [
            "Уведомления Windows на часах",
            "ウォッチへ転送する Windows 通知",
            "同步到手表的 Windows 通知",
            "워치로 전송된 Windows 알림",
        ],
        "Refresh All" => ["Обновить всё", "すべて更新", "全部刷新", "모두 새로고침"],
        "Refresh" => ["Обновить", "更新", "刷新", "새로고침"],
        "Find Watch" => ["Найти часы", "ウォッチを探す", "查找手表", "워치 찾기"],
        "Stop Ring" => ["Стоп звонок", "鳴動停止", "停止响铃", "울림 중지"],

        // Health & Alarms
        "Sensors and goals" => ["Датчики и цели", "センサーと目標", "传感器与目标", "센서 및 목표"],
        "Sync Health" => ["Синхр.", "同期", "同步健康", "동기화"],
        "High HR · On" => ["Выс. пульс · Вкл", "高心拍 · オン", "高心率 · 开", "고심박 · 켜짐"],
        "High HR · Off" => ["Выс. пульс · Выкл", "高心拍 · オフ", "高心率 · 关", "고심박 · 꺼짐"],
        "Low HR · On" => ["Низ. пульс · Вкл", "低心拍 · オン", "低心率 · 开", "저심박 · 켜짐"],
        "Low HR · Off" => ["Низ. пульс · Выкл", "低心拍 · オフ", "低心率 · 关", "저심박 · 꺼짐"],
        "Alert above" => ["Выше", "上限アラート", "高于提醒", "상한 알림"],
        "Alert below" => ["Ниже", "下限アラート", "低于提醒", "하한 알림"],
        "Daily step goal" => ["Цель шагов", "1日の歩数目標", "每日步数目标", "일일 걸음 목표"],
        "Apply Sensor Settings to Watch D3" => [
            "Применить настройки датчиков на Watch D3",
            "センサー設定を Watch D3 に適用",
            "将传感器设置应用到 Watch D3",
            "Watch D3에 센서 설정 적용",
        ],
        "Alarms · up to 5" => ["Будильники · до 5", "アラーム · 最大5件", "闹钟 · 最多 5 个", "알람 · 최대 5개"],

        // Audio & Apps + Huawei ID
        "Music" => ["Музыка", "音楽", "音乐", "음악"],
        "Apps" => ["Приложения", "アプリ", "应用", "앱"],
        "+ Upload Audio" => ["+ Загрузить", "+ 音声を追加", "+ 上传音频", "+ 오디오 업로드"],
        "+ Install .hap" => ["+ Установить .hap", "+ .hap を導入", "+ 安装 .hap", "+ .hap 설치"],
        "Save ID" => ["Сохранить ID", "ID を保存", "保存 ID", "ID 저장"],
        "Clear ID" => ["Очистить ID", "ID を消去", "清除 ID", "ID 삭제"],
        "Forget session" => ["Забыть сессию", "セッション削除", "忘记会话", "세션 삭제"],
        "Confirm forget?" => ["Точно забыть?", "本当に削除？", "确认忘记？", "정말 삭제?"],

        // Elbow tracker
        "Tracker off" => ["Трекер выключен", "トラッカー停止中", "追踪器已关闭", "트래커 꺼짐"],
        "Enable tracker" => ["Включить трекер", "トラッカーを有効化", "启用追踪器", "트래커 켜기"],
        "Stop tracker" => ["Остановить трекер", "トラッカーを停止", "停止追踪器", "트래커 중지"],
        "Install driver" => ["Установить драйвер", "ドライバをインストール", "安装驱动", "드라이버 설치"],
        "Waiting for SteamVR" => ["Ожидание SteamVR", "SteamVR 待機中", "等待 SteamVR", "SteamVR 대기 중"],
        "Tracking live in SteamVR" => ["Активен в SteamVR", "SteamVR で稼働中", "SteamVR 追踪运行中", "SteamVR 추적 활성"],
        "SteamVR driver not installed" => ["Драйвер SteamVR не установлен", "SteamVR ドライバ未導入", "未安装 SteamVR 驱动", "SteamVR 드라이버 미설치"],
        "Restart SteamVR to activate" => ["Перезапустите SteamVR", "SteamVR を再起動してください", "请重启 SteamVR 以生效", "SteamVR를 재시작하세요"],
        "Waiting for headset & controller" => [
            "Ожидание шлема и контроллера",
            "ヘッドセットとコントローラー待機中",
            "等待头显和手柄信号",
            "헤드셋 및 컨트롤러 대기 중",
        ],
        "Zero watch" => ["Сброс часов", "ウォッチ基準合わせ", "校准手表零点", "워치 영점"],
        "T-Pose Calibrate" => ["Калибровка T-Pose", "Tポーズキャリブレーション", "T-Pose 校准", "T-포즈 캘리브레이션"],
        "Left" => ["Левая", "左腕", "左手", "왼팔"],
        "Right" => ["Правая", "右腕", "右手", "오른팔"],
        "Both arms" => ["Обе руки", "両腕", "双手", "양팔"],

        // Wave 1: Chatbox 2.0, Haptic presets, VRCFury, Wrist gestures
        "+ Track" => ["+ Трек", "+ 再生曲", "+ 音乐", "+ 재생 곡"],
        "AFK + Zone" => ["AFK + Зона", "AFK + ゾーン", "AFK + 区间", "AFK + 구간"],
        "Haptic" => ["Вибро", "振動", "震动", "진동"],
        "Tap" => ["Короткий", "タップ", "轻点", "짧게"],
        "Double tap" => ["Двойной", "ダブル", "双击", "두 번"],
        "Soft wave" => ["Мягкий", "ソフト", "轻柔", "부드럽게"],
        "Strong pulse" => ["Сильный", "強め", "强震", "강하게"],
        "Heartbeat" => ["Сердце", "鼓動", "心跳", "심박"],
        "VRCFury prefab" => ["Префаб VRCFury", "VRCFury 出力", "导出 VRCFury", "VRCFury 내보내기"],
        "Wrist gestures" => ["Жесты запястьем", "手首ジェスチャー", "手腕手势", "손목 제스처"],
        "Twist" => ["Поворот", "ひねり", "翻转", "비틀기"],
        "Shake" => ["Встрях", "シェイク", "摇晃", "흔들기"],
        "VRChat OSC pulse" => ["OSC-импульс VRChat", "VRChat OSC パルス", "VRChat OSC 脉冲", "VRChat OSC 펄스"],
        "VRChat mic mute" => ["Мьют в VRChat", "VRChat マイク切替", "VRChat 麦克风静音", "VRChat 마이크 음소거"],
        "Play / Pause media" => ["Пауза / Плей", "再生 / 一時停止", "播放 / 暂停媒体", "미디어 재생/일시정지"],
        "Next media track" => ["След. трек", "次のトラック", "下一曲", "다음 트랙"],
        "Recalibrate T-pose" => ["Калибровка T-pose", "Tポーズ再校正", "重新校准 T-Pose", "T-포즈 재보정"],

        // Wave 2: Bluetooth Health, Smart Notifications, Health CSV, Mini-Widget
        "BT Health: Optimal" => ["Bluetooth: Оптимально", "BT 状態: 良好", "蓝牙状态: 最佳", "BT 상태: 최적"],
        "BT Power-Save Active" => ["Энергосбережение BT", "BT 省電力が有効", "蓝牙省电已启用", "BT 절전 활성"],
        "BT Service Manual" => ["Служба BT: вручную", "BT サービス手動", "蓝牙服务为手动", "BT 서비스 수동"],
        "Fix BT (UAC)" => ["Починить BT", "BT 最適化", "优化蓝牙", "BT 최적화"],
        "Messengers only" => ["Только мессенджеры", "メッセージのみ", "仅消息应用", "메신저만"],
        "DND fullscreen" => ["Без игр (DND)", "全画面 DND", "全屏免打扰", "전체화면 방해금지"],
        "Export CSV" => ["Экспорт CSV", "CSV 出力", "导出 CSV", "CSV 내보내기"],
        "Mini-Widget" => ["Мини-виджет", "ミニウィジェット", "迷你悬浮窗", "미니 위젯"],

        // Wave 3: Screen Studio 2.0
        "Photo…" => ["Фото…", "写真…", "照片…", "사진…"],
        "Video / GIF…" => ["Видео / GIF…", "動画 / GIF…", "视频 / GIF…", "동영상 / GIF…"],
        "VRChat photo" => ["Фото VRChat", "VRChat写真", "VRChat 截图", "VRChat 사진"],
        "Procedural" => ["Узоры", "パターン", "程序纹理", "패턴"],
        "Style presets" => ["Стили", "スタイルプリセット", "风格预设", "스타일 프리셋"],
        "Import .pulseface…" => ["Импорт .pulseface…", ".pulseface 読込…", "导入 .pulseface…", ".pulseface 가져오기…"],
        "Export .pulseface…" => ["Экспорт .pulseface…", ".pulseface 保存…", "导出 .pulseface…", ".pulseface 내보내기…"],
        "Install FFmpeg" => ["Скачать FFmpeg", "FFmpeg を導入", "一键安装 FFmpeg", "FFmpeg 설치"],
        "Drop media or .pulseface" => ["Перетащите файл сюда", "メディアをドロップ", "拖放媒体或 .pulseface", "미디어 / .pulseface 드롭"],

        // Wave 4: Multi-Device, BLE 0x180D & Onboarding
        "BLE Heart Rate (0x180D)" => ["BLE Пульсометр (0x180D)", "BLE 心拍計 (0x180D)", "BLE 心率计 (0x180D)", "BLE 심박계 (0x180D)"],
        "Switch watch" => ["Сменить часы", "ウォッチ切替", "切换手表", "워치 전환"],
        "Scan & Connect" => ["Поиск и подкл.", "スキャンして接続", "扫描并连接", "스캔 및 연결"],
        "Scan devices" => ["Искать датчики", "デバイス検索", "扫描设备", "장치 검색"],
        "Scanning…" => ["Поиск…", "スキャン中…", "正在扫描…", "스캔 중…"],
        "Streaming" => ["Поток активен", "受信中", "传输中", "스트리밍 중"],
        "Setup wizard" => ["Мастер настройки", "初期セットアップ", "设置向导", "설정 마법사"],
        "Step" => ["Шаг", "ステップ", "步骤", "단계"],
        "Welcome to Nyades Pulse" => ["Добро пожаловать в Nyades Pulse", "Nyades Pulse へようこそ", "欢迎使用 Nyades Pulse", "Nyades Pulse에 오신 것을 환영합니다"],
        "Pick your language and Liquid Glass look — changes preview live." => [
            "Выберите язык и стиль Liquid Glass — изменения видны сразу.",
            "言語と Liquid Glass テーマを選択してください（即時反映）。",
            "选择语言与 Liquid Glass 外观 — 更改实时生效。",
            "언어와 Liquid Glass 테마를 선택하세요 (실시간 미리보기).",
        ],
        "Choose your heart-rate source" => ["Выберите источник пульса", "心拍センサーを選択", "选择心率来源", "심박 소스 선택"],
        "Works with Huawei Watches over Bluetooth Classic and standard BLE 0x180D monitors." => [
            "Работает с часами Huawei (Classic RFCOMM) и любыми BLE 0x180D датчиками.",
            "Huawei Watch (Classic RFCOMM) と標準 BLE 0x180D 心拍計に対応。",
            "支持华为手表蓝牙经典协议及标准 BLE 0x180D 心率设备。",
            "Huawei 워치(Classic RFCOMM)와 표준 BLE 0x180D 심박계를 지원합니다.",
        ],
        "Tailor your workspace" => ["Настройте функции", "機能をカスタマイズ", "自定义工作区", "작업 공간 맞춤 설정"],
        "Toggle the features you want ready on day one — everything stays changeable later." => [
            "Включите нужные функции сразу — всё можно изменить в любой момент.",
            "最初から使いたい機能をオンにできます（後から変更可能）。",
            "勾选首次启动即可使用的功能 — 之后随时可以更改。",
            "처음부터 사용할 기능을 켜세요 — 언제든 변경 가능합니다.",
        ],
        "Huawei Watch" => ["Часы Huawei", "Huawei Watch", "华为手表", "Huawei 워치"],
        "Skip" => ["Пропустить", "スキップ", "跳过", "건너뛰기"],
        "Next →" => ["Далее →", "次へ →", "下一步 →", "다음 →"],
        "Start using Pulse" => ["Начать работу", "Pulse を開始", "开始使用 Pulse", "Pulse 시작하기"],
        "VRChat OSC & Chatbox 2.0" => ["VRChat OSC и Chatbox 2.0", "VRChat OSC & チャットボックス 2.0", "VRChat OSC 与聊天框 2.0", "VRChat OSC & 챗박스 2.0"],

        // Phone Bridge (Android APK)
        "Phone" => ["Телефон", "スマホ", "手机", "휴대폰"],
        "Phone Bridge (Android APK)" => ["Мост телефона (Android APK)", "スマホブリッジ (Android APK)", "手机桥接 (Android APK)", "폰 브릿지 (Android APK)"],
        "Nearby phones running Nyades Pulse APK" => ["Телефоны рядом с Nyades Pulse APK", "近くの Nyades Pulse APK 端末", "附近运行 Nyades Pulse APK 的手机", "주변 Nyades Pulse APK 휴대폰"],
        "Use phone" => ["Выбрать", "選択", "使用", "선택"],
        "Phone IP or host" => ["IP или адрес телефона", "スマホの IP / ホスト", "手机 IP 或主机", "휴대폰 IP / 호스트"],
        "Port" => ["Порт", "ポート", "端口", "포트"],
        "6-digit PIN" => ["6-значный PIN", "6桁 PIN", "6 位配对 PIN", "6자리 PIN"],
        "Connect via Phone" => ["Подкл. через телефон", "スマホ経由で接続", "通过手机连接", "휴대폰으로 연결"],
        "Pair via Phone" => ["Сопрячь через тел.", "スマホ経由でペアリング", "通过手机配对", "휴대폰으로 페어링"],
        "Connecting…" => ["Подключение…", "接続中…", "正在连接…", "연결 중…"],

        // Watch faces & History
        "Open Screen Studio →" => ["Открыть Студию →", "スタジオを開く →", "打开表盘工作室 →", "스튜디오 열기 →"],
        "Refresh Slots" => ["Обновить слоты", "スロット更新", "刷新槽位", "슬롯 새로고침"],
        "Activate" => ["Включить", "適用", "启用", "적용"],
        "Delete" => ["Удалить", "削除", "删除", "삭제"],
        "Confirm?" => ["Точно?", "確認？", "确认？", "확인?"],
        "Pick .hwt…" => ["Выбрать .hwt…", ".hwt を選択…", "选择 .hwt…", ".hwt 선택…"],
        "Replace Slot" => ["Заменить слот", "スロット置換", "替换槽位", "슬롯 교체"],
        "All readings" => ["Все записи", "すべての記録", "全部读数", "모든 기록"],
        "Back to readings" => ["К записям", "記録へ戻る", "返回读数", "기록으로 돌아가기"],
        "1 h" => ["1 ч", "1時間", "1 小时", "1시간"],
        "24 h" => ["24 ч", "24時間", "24 小时", "24시간"],
        "7 days" => ["7 дн.", "7日間", "7 天", "7일"],
        "30 days" => ["30 дн.", "30日間", "30 天", "30일"],
        "All time" => ["Всё время", "全期間", "全部时间", "전체"],

        _ => return key,
    };
    row.get(idx).copied().unwrap_or(key)
}

pub fn received_ago(lang: Lang, secs: u32) -> String {
    match lang {
        Lang::En => format!("Received {secs}s ago"),
        Lang::Ru => format!("Получено {secs} с назад"),
        Lang::Ja => format!("{secs}秒前に受信"),
        Lang::Zh => format!("{secs} 秒前收到"),
        Lang::Ko => format!("{secs}초 전 수신"),
    }
}

pub fn battery_label(lang: Lang, name: &str, pct: u8) -> String {
    match lang {
        Lang::En => format!("{name}  ·  {pct}% battery   ›"),
        Lang::Ru => format!("{name}  ·  заряд {pct}%   ›"),
        Lang::Ja => format!("{name}  ·  電池 {pct}%   ›"),
        Lang::Zh => format!("{name}  ·  电量 {pct}%   ›"),
        Lang::Ko => format!("{name}  ·  배터리 {pct}%   ›"),
    }
}

pub fn local_history_count(lang: Lang, n: usize) -> String {
    match lang {
        Lang::En => format!("Local history · {n} readings"),
        Lang::Ru => format!("Локальная история · {n} записей"),
        Lang::Ja => format!("ローカル履歴 · {n} 件"),
        Lang::Zh => format!("本地历史 · {n} 条记录"),
        Lang::Ko => format!("로컬 기록 · {n}개"),
    }
}

pub fn update_ready_tag(lang: Lang, version: &str) -> String {
    match lang {
        Lang::En => format!("v{version} ready"),
        Lang::Ru => format!("v{version} готова"),
        Lang::Ja => format!("v{version} 利用可能"),
        Lang::Zh => format!("v{version} 可用"),
        Lang::Ko => format!("v{version} 준비됨"),
    }
}

pub fn update_up_to_date_tag(lang: Lang, version: &str) -> String {
    match lang {
        Lang::En => format!("v{version} · Up to date"),
        Lang::Ru => format!("v{version} · Актуальна"),
        Lang::Ja => format!("v{version} · 最新"),
        Lang::Zh => format!("v{version} · 最新"),
        Lang::Ko => format!("v{version} · 최신"),
    }
}

pub fn update_available_headline(lang: Lang, version: &str) -> String {
    match lang {
        Lang::En => format!("Nyades Pulse v{version} is available"),
        Lang::Ru => format!("Доступна Nyades Pulse v{version}"),
        Lang::Ja => format!("Nyades Pulse v{version} が利用可能です"),
        Lang::Zh => format!("Nyades Pulse v{version} 已发布"),
        Lang::Ko => format!("Nyades Pulse v{version} 사용 가능"),
    }
}

pub fn install_and_restart(lang: Lang, version: &str) -> String {
    match lang {
        Lang::En => format!("Install v{version} & restart"),
        Lang::Ru => format!("Установить v{version} и перезапустить"),
        Lang::Ja => format!("v{version} を導入して再起動"),
        Lang::Zh => format!("安装 v{version} 并重启"),
        Lang::Ko => format!("v{version} 설치 및 재시작"),
    }
}

pub fn latest_version_detail(lang: Lang, version: &str) -> String {
    match lang {
        Lang::En => format!("You are running the latest stable release (v{version})."),
        Lang::Ru => format!("У вас установлена последняя стабильная версия (v{version})."),
        Lang::Ja => format!("最新の安定版 (v{version}) を使用しています。"),
        Lang::Zh => format!("当前已是最新稳定版 (v{version})。"),
        Lang::Ko => format!("최신 안정 버전(v{version})을 사용 중입니다."),
    }
}

pub fn outputs_header(lang: Lang, built_in: usize, custom: usize) -> String {
    match lang {
        Lang::En => format!("Outputs   ·   {built_in} built-in, {custom} custom"),
        Lang::Ru => format!("Выводы   ·   {built_in} встроен., {custom} своих"),
        Lang::Ja => format!("出力   ·   標準 {built_in}、カスタム {custom}"),
        Lang::Zh => format!("输出   ·   {built_in} 内置，{custom} 自定义"),
        Lang::Ko => format!("출력   ·   기본 {built_in}, 사용자 {custom}"),
    }
}

pub fn normalized_hr_label(lang: Lang, norm: &str) -> String {
    match lang {
        Lang::En => format!("Normalized HR  ·  {norm}"),
        Lang::Ru => format!("Норм. пульс  ·  {norm}"),
        Lang::Ja => format!("正規化心拍  ·  {norm}"),
        Lang::Zh => format!("归一化心率  ·  {norm}"),
        Lang::Ko => format!("정규화 심박  ·  {norm}"),
    }
}

pub fn zones_enabled(lang: Lang, n: usize) -> String {
    match lang {
        Lang::En => format!("{n} of 8 zones enabled"),
        Lang::Ru => format!("Включено {n} из 8 зон"),
        Lang::Ja => format!("8ゾーン中 {n} 個が有効"),
        Lang::Zh => format!("已启用 {n} / 8 个区域"),
        Lang::Ko => format!("8개 중 {n}개 영역 활성"),
    }
}

pub fn paused_blur_label(lang: Lang, blur: u8) -> String {
    match lang {
        Lang::En => format!("Paused   ·   {blur}%"),
        Lang::Ru => format!("Пауза   ·   {blur}%"),
        Lang::Ja => format!("停止中   ·   {blur}%"),
        Lang::Zh => format!("已暂停   ·   {blur}%"),
        Lang::Ko => format!("일시정지   ·   {blur}%"),
    }
}

pub fn opacity_saved_label(lang: Lang, opacity: u8) -> String {
    match lang {
        Lang::En => format!("Background opacity  ·  {opacity}% saved"),
        Lang::Ru => format!("Плотность фона  ·  сохранено {opacity}%"),
        Lang::Ja => format!("背景の不透明度  ·  {opacity}% 保存済み"),
        Lang::Zh => format!("背景不透明度  ·  已保存 {opacity}%"),
        Lang::Ko => format!("배경 불투명도  ·  {opacity}% 저장됨"),
    }
}

pub fn step_progress_badge(lang: Lang, step: usize, total: usize) -> String {
    match lang {
        Lang::En => format!("Step {step} / {total}"),
        Lang::Ru => format!("Этап {step} / {total}"),
        Lang::Ja => format!("ステップ {step} / {total}"),
        Lang::Zh => format!("步骤 {step} / {total}"),
        Lang::Ko => format!("단계 {step} / {total}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_roundtrip_and_core_translations_are_distinct() {
        for lang in Lang::ALL {
            assert_eq!(Lang::parse(lang.code()), lang);
            assert!(!lang.native_name().is_empty());
        }
        assert_eq!(Lang::parse("ru-RU"), Lang::Ru);
        assert_eq!(Lang::parse("ja-JP"), Lang::Ja);
        assert_eq!(Lang::parse("zh-CN"), Lang::Zh);
        assert_eq!(Lang::parse("ko-KR"), Lang::Ko);
        assert_eq!(Lang::parse("unknown"), Lang::En);

        for key in [
            "OSC output",
            "Options",
            "Appearance",
            "Language",
            "Start with Windows",
            "Updates",
            "Repair Bluetooth",
            "Themes",
            "Glass & effects",
        ] {
            for lang in [Lang::Ru, Lang::Ja, Lang::Zh, Lang::Ko] {
                let translated = tr(lang, key);
                assert!(!translated.is_empty());
                assert_ne!(translated, key, "missing translation for {lang:?}: {key}");
            }
        }
    }

    #[test]
    fn canvas_resolves_glyphs_for_all_supported_languages() -> Result<(), String> {
        let mut cv = crate::canvas::Canvas::new()?;
        cv.begin(640, 120, 1.0, 0x08080a);
        for lang in Lang::ALL {
            let sample = format!(
                "{} · {} · {}",
                lang.native_name(),
                tr(lang, "OSC output"),
                tr(lang, "Appearance")
            );
            let width = cv.measure(crate::canvas::Font::Semibold, 14.0, &sample);
            assert!(width > 40.0, "empty glyph metrics for {lang:?}: {sample}");
            cv.text(crate::canvas::Font::Semibold, 14.0, 10.0, 10.0, 0xffffff, &sample);
        }
        Ok(())
    }

    #[test]
    fn shell_and_appearance_labels_fit_without_truncation_in_all_languages() -> Result<(), String> {
        use crate::canvas::Font;
        let mut cv = crate::canvas::Canvas::new()?;
        cv.begin(640, 120, 1.0, 0x08080a);
        let checks: &[(&[&str], Font, f32, f32)] = &[
            // Sidebar nav items (Rect w=152, text_clip max_w=142)
            (
                &[
                    "Pulse",
                    "Touch alerts",
                    "OSC output",
                    "History",
                    "Connection",
                    "Notifications",
                    "Health & alarms",
                    "Audio & apps",
                    "Elbow tracker",
                    "Screen Studio",
                    "Watch faces",
                ],
                Font::Semibold,
                15.0,
                142.0,
            ),
            // Top bar Options (w=80 -> 70) and Appearance (w=115 -> 105)
            (&["Options"], Font::Semibold, 14.0, 70.0),
            (&["Appearance"], Font::Semibold, 14.0, 105.0),
            // Appearance 4-role tabs (tab_w=71, r.w - 11 - 10 = 50)
            (&["BG", "Panel", "Text", "Accent"], Font::Semibold, 11.5, 50.0),
            // Appearance buttons
            (&["Done"], Font::Semibold, 13.0, 68.0),
            (&["Copy preset"], Font::Semibold, 13.0, 130.0),
            (&["Reset hue"], Font::Semibold, 13.0, 72.0),
            (&["Reset appearance"], Font::Semibold, 13.0, 166.0),
            // 5-stage Connection screen stage titles, right-side status tags, and per-stage fix buttons
            (
                &[
                    "Find Watch D3",
                    "Windows Bluetooth",
                    "Watch RFCOMM link",
                    "Watch D3 confirmation",
                    "Sync & ready",
                ],
                Font::Semibold,
                14.0,
                620.0,
            ),
            (&["Done", "In progress…", "Attention", "Waiting"], Font::Semibold, 12.5, 170.0),
            (
                &["Open Bluetooth", "Repair Bluetooth", "Open Huawei ID", "Pair watch"],
                Font::Semibold,
                14.0,
                180.0,
            ),
            (
                &["Reconnect", "Sync time", "Find watch", "Stop ring", "Reset stats", "Disconnect"],
                Font::Semibold,
                14.0,
                156.0,
            ),
            (&["No prompt on your watch?"], Font::Semibold, 14.0, 232.0),
        ];
        let mut bad = Vec::new();
        for &(keys, font, px, max_w) in checks {
            for &key in keys {
                for lang in Lang::ALL {
                    let label = tr(lang, key);
                    let w = cv.measure(font, px, label);
                    if w > max_w {
                        bad.push(format!("{lang:?} {key:?} -> {label:?} ({w:.1} > {max_w:.1})"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "overflowing labels:\n{}", bad.join("\n"));
        Ok(())
    }
}
