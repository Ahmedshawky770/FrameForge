    import { invoke } from '@tauri-apps/api/core';

    // ---- i18n strings ----
    const STRINGS = {
      en: {
        'btn.open': 'Open File',
        'btn.play': 'Play/Pause',
        'btn.pause': 'Pause',
        'btn.step': 'Step Frame',
        'btn.stepBack': 'Step Back',
        'btn.stepForward': 'Step Forward',
        'btn.locale': 'Language',
        'btn.theme': 'Theme',
        'btn.fullscreen': 'Fullscreen',
        'btn.export': 'Export',
        'btn.saveProject': 'Save Project',
        'btn.loadProject': 'Load Project',
        'btn.cancel': 'Cancel',
        'btn.confirm': 'Export',
        'btn.remove': 'Remove',
        'btn.moveUp': 'Move up',
        'btn.moveDown': 'Move down',
        'btn.split': 'Split',
        'btn.mute': 'Mute',
        'btn.muted': 'Muted',
        'btn.scrubPrev': 'Prev Frame',
        'btn.scrubNext': 'Next Frame',
        'btn.merge': 'Merge Videos',
        'tab.clips': 'Clips',
        'tab.ranges': 'Ranges',
        'tab.export': 'Export',
        'tab.split': 'Split',
        'tab.sync': 'Sync',
        'btn.exportWithSync': 'Export with sync sound and video',
        'msg.exportWithSyncSoon': 'Export with sync is not available yet.',
        'tab.sections': 'Project sections',
        'label.project': 'Project',
        'skip.content': 'Skip to main content',
        'btn.undo': 'Undo',
        'btn.redo': 'Redo',
        'btn.mergeAdd': 'Add Videos',
        'btn.mergeExport': 'Merge & Export',
        'btn.back': 'Back',
        'btn.addDeleteRange': 'Add',
        'btn.exportDeleted': 'Export Without Deleted',
        'btn.previewEdit': 'Preview: Edited',
        'btn.previewAroundCut': 'Around Cut',
        'label.deleteRanges': 'Delete Ranges',
        'label.mergeTitle': 'Merge Videos',
        'label.mergeEmpty': 'No videos added. Click "Add Videos" to select files.',
        'label.from': 'From',
        'label.to': 'To',
        'msg.delete-ranges-added': 'Delete range added',
        'msg.delete-ranges-removed': 'Delete range removed',
        'msg.merge-added': 'Videos added to merge list',
        'msg.merge-empty': 'Add at least 2 videos to merge',
        'msg.merge-exported': 'Merge export started',
        'msg.no-video': 'Load a video first to delete ranges',
        'msg.export-failed': 'Export failed: {error}',
        'msg.save-failed': 'Save failed: {error}',
        'msg.merge-failed': 'Merge export failed: {error}',
        'msg.clip-split': 'Clip split into 2 parts',
        'msg.confirm-remove-clip': 'Remove this clip?',
        'msg.confirm-remove-range': 'Remove this delete range?',
        'msg.undo': 'Undo',
        'msg.redo': 'Redo',
        'msg.nothing-to-redo': 'Nothing to redo',
        'msg.nothing-to-undo': 'Nothing to undo',
        'msg.duration-failed': 'Could not get duration for: {name}',
        'msg.scrub-prev-failed': 'Scrub prev failed: {error}',
        'msg.scrub-next-failed': 'Scrub next failed: {error}',
        'msg.mute-failed': 'Mute failed: {error}',
        'msg.cancel-failed': 'Cancel failed: {error}',
        'msg.diagnostics-failed': 'Diagnostics failed: {error}',
        'locale.en': 'English',
        'locale.ar': 'العربية',
        'label.time': 'Time',
        'label.speed': 'Speed',
        'label.subtitles': 'Subtitles',
        'label.subtitlesOff': 'Off',
        'btn.loadSubtitle': 'Load…',
        'label.subtitleVisible': 'Visible',
        'btn.apply': 'Apply',
        'label.hwdec': 'HW decoding (hwdec)',
        'label.vo': 'Video output (vo)',
        'label.volume': 'Volume',
        'label.avsync': 'A/V Sync',
        'label.ranges': 'Ranges',
        'label.avsyncMs': 'Audio delay in milliseconds (positive = audio later)',
        'label.ms': 'ms',
        'note.avsyncPlaybackOnly': 'Applies to playback; use “Export with sync” to bake it into a file.',
        'btn.audioEarlier': 'Audio earlier',
        'btn.audioLater': 'Audio later',
        'btn.avsyncReset': 'Reset',
        'title.avsync': 'Fix audio that is ahead of or behind the picture. Playback only; the file is not changed.',
        'msg.avsyncSuggestion': 'Suggested: {ms} ms (estimate — verify by ear)',
        'label.in': 'In',
        'label.out': 'Out',
        'label.rangeOffset': 'Offset',
        'btn.setIn': 'Set In',
        'btn.setOut': 'Set Out',
        'btn.addRange': 'Add Range',
        'btn.removeRange': 'Remove range',
        'msg.rangeNeedInOut': 'Set In and Out from the playhead first.',
        'msg.rangeInvalid': 'Invalid range or offset.',
        'msg.rangeOverlap': 'This range overlaps an existing one.',
        'note.boundaryLatency': 'Range switching happens on seek and on the playhead poll, so a boundary can take up to ~0.5 s to apply.',
        'note.avsyncExportSmartRender': 'Export with sync forces full re-encode (audio re-encoded); smart copy path not used for sync export.',
        'label.encoder': 'Encoder',
        'label.preset': 'Preset',
        'label.destination': 'Destination',
        'label.progress': 'Progress',
        'label.clips': 'Clips',
        'status.idle': 'Idle',
        'status.loading': 'Loading...',
        'hint.wayland': 'Video renders via mpv X11 embedding. Running on Wayland may degrade performance.',
        'modal.exportTitle': 'Export Video',
        'hint.keys': 'Space: play/pause • ←/→: step • ↑/↓: volume • J/K/L: transport • O: open • dbl-click time to edit',
        'msg.loaded': 'Loaded: {name}',
        'msg.load-failed': 'Load failed: {error}',
        'msg.unsupported-locale': 'Unsupported locale',
        'msg.export-complete': 'Export complete: {name}',
        'msg.save-complete': 'Project saved',
        'msg.load-complete': 'Project loaded',
        'msg.opFailed': 'Operation failed: {error}',
        'msg.localeChanged': 'Language: {name}',
        'compat.lossless': 'Lossless OK',
        'compat.reencode': 'Re-encode needed',
        'msg.invalid-time': 'Invalid time',
        'msg.trim-applied': 'Trim applied',
        'msg.trim-reset': 'Trim reset',
        'msg.out-before-in': 'Out point must be after In point',
        'msg.playhead-outside-clip': 'Move playhead inside the clip range to split',
        'msg.invalid-range': 'Invalid range',
        'msg.no-delete-ranges': 'No delete ranges',
        'msg.no-cuts': 'No cuts to preview',
        'msg.export-cancelled': 'Export cancelled',
        'msg.preview-edited': 'Preview: Edited',
        'msg.preview-original': 'Preview: Original',
        'msg.previewing-cuts': 'Previewing cuts...',
        'msg.invalid-duration': 'Invalid video duration',
        'btn.unmute': 'Unmute',
        'title.toggleEditedPreview': 'Toggle edited/original preview (P)',
        'title.playAroundCut': 'Play 3s before and after each cut',
        'app.title': 'FrameForge — Video Player',
        'msg.error': 'Error: {error}',
        'msg.scrub-error': 'Scrub error: {error}',
        'msg.dialog-error': 'Dialog error: {error}',
        'diag.title': '=== MPV Diagnostics ===',
        'diag.lastError': 'Last Error: {value}',
        'diag.videoOutput': 'Video Output (vo): {value}',
        'diag.hwDecoding': 'HW Decoding (hwdec): {value}',
        'diag.tracks': 'Tracks:',
        'diag.noTracks': '  (no tracks found)',
        'diag.scrubLatency': 'Scrub latency:',
        'diag.latency': '  p50: {p50}ms  p95: {p95}ms  (n={n})',
        'diag.environment': 'Environment:',
        'diag.userAgent': '  User Agent: {value}',
        'diag.platform': '  Platform: {value}',
        'diag.screen': '  Screen: {w}x{h}',
        'diag.window': '  Window: {w}x{h}',
        'diag.none': '(none)',
        'diag.unknown': '(unknown)',
        'aria.videoPlayer': 'Video player',
        'aria.playVideo': 'Play video',
        'aria.timelineSeek': 'Timeline seek',
        'aria.scrubber': 'Timeline scrubber',
        'aria.projectEditor': 'Project editor',
        'aria.clipList': 'Clip list',
        'aria.mergeList': 'Merge list',
        'aria.dragDrop': 'Drag and drop reordering',
        'title.doubleClickTime': 'Double-click to edit time',
        'title.scrubLatency': 'Scrub latency p50/p95',
        'title.muteUnmute': 'Mute/Unmute',
        'title.arabicDigits': 'Arabic-Indic digits',
        'title.fullscreenF': 'Fullscreen (F)',
        'title.diagnostics': 'Diagnostics',
        'title.collapseExpand': 'Collapse/expand panel',
        'title.applyTrim': 'Apply trim',
        'title.resetTrim': 'Reset trim',
        'title.splitAtPlayhead': 'Split at playhead',
        'title.dragToReorder': 'Drag to reorder',
        'label.name': 'Name',
        'label.noClipsYet': 'No clips yet',
        'label.openVideoToStart': 'Open a video to start editing',
        'label.applyGlobalToExport': 'Apply global offset to entire exported file',
        'label.noVideosAdded': 'No videos added',
        'label.clickAddVideos': 'Click "Add Videos" to select files',
        'label.clip': 'Clip',
        'label.in': 'In',
        'label.out': 'Out',
        'label.timeInput': 'Time input',
        'label.durationCounter': 'Original {original} ← Output {output}',
        'label.splitTitle': 'Split Video',
        'btn.expandPanel': 'Expand project panel',
        'btn.collapsePanel': 'Collapse project panel',
        'btn.cancelExport': 'Cancel Export',
        'btn.splitExport': 'Split & Export',
        'btn.applyTrim': 'Apply trim',
        'btn.resetTrim': 'Reset trim',
        'btn.splitAtPlayhead': 'Split at playhead',
        'btn.dragToReorder': 'Drag to reorder',
        'msg.themeError': 'Theme error: {error}',
        'msg.enterOutputName': 'Enter output name',
        'msg.splitExportComplete': 'Split export complete',
        'aria.clipSummary': 'Clip {index}: {name}, {start} to {end}',
        'encoder.copy': 'Copy (lossless stream copy)',
        'encoder.x264': 'x264 (H.264)',
        'encoder.x265': 'x265 (H.265/HEVC)',
        'encoder.svtav1': 'SVT-AV1',
        'encoder.vaapi': 'VAAPI',
        'encoder.nvenc': 'NVENC',
        'preset.fast': 'Fast',
        'preset.medium': 'Medium',
        'preset.slow': 'Slow',
      },
      'ar': {
        'btn.open': 'فتح ملف',
        'btn.play': 'تشغيل/إيقاف',
        'btn.pause': 'إيقاف',
        'btn.step': 'تقديم إطار',
        'btn.stepBack': 'إطار للخلف',
        'btn.stepForward': 'إطار للأمام',
        'btn.locale': 'اللغة',
        'btn.theme': 'المظهر',
        'btn.fullscreen': 'شاشة كاملة',
        'btn.export': 'تصدير',
        'btn.saveProject': 'حفظ المشروع',
        'btn.loadProject': 'تحميل المشروع',
'btn.cancel': 'إلغاء',
        'btn.confirm': 'تصدير',
        'btn.remove': 'إزالة',
        'btn.moveUp': 'نقل لأعلى',
        'btn.moveDown': 'نقل لأسفل',
        'btn.split': 'تقسيم',
        'btn.mute': 'كتم',
        'btn.muted': 'مكتوم',
        'btn.scrubPrev': 'إطار سابق',
        'btn.scrubNext': 'إطار تالٍ',
        'btn.merge': 'دمج فيديوهات',
        'tab.clips': 'مقاطع',
        'tab.ranges': 'فترات',
        'tab.export': 'تصدير',
        'tab.split': 'تقسيم',
        'tab.sync': 'المزامنة',
        'btn.exportWithSync': 'تصدير مع مزامنة الصوت والصورة',
        'msg.exportWithSyncSoon': 'التصدير مع المزامنة غير متاح بعد.',
        'tab.sections': 'أقسام المشروع',
        'label.project': 'المشروع',
        'skip.content': 'تخطي إلى المحتوى الرئيسي',
        'btn.undo': 'تراجع',
        'btn.redo': 'إعادة',
        'btn.mergeAdd': 'إضافة فيديوهات',
        'btn.mergeExport': 'دمج وتصدير',
        'btn.back': 'رجوع',
        'btn.addDeleteRange': 'إضافة',
        'btn.exportDeleted': 'تصدير بدون المحذوفة',
        'btn.previewEdit': 'معاينة: مُحرَّر',
        'btn.previewAroundCut': 'حول القطع',
        'label.deleteRanges': 'فترات الحذف',
        'label.mergeTitle': 'دمج الفيديوهات',
        'label.mergeEmpty': 'لم تُضف فيديوهات بعد. اضغط "إضافة فيديوهات".',
        'label.from': 'من',
        'label.to': 'إلى',
        'msg.delete-ranges-added': 'أُضيفت فترة الحذف',
        'msg.delete-ranges-removed': 'أُزيلت فترة الحذف',
        'msg.merge-added': 'أُضافت الفيديوهات إلى قائمة الدمج',
        'msg.merge-empty': 'أضف فيديوهين على الأقل للدمج',
        'msg.merge-exported': 'بدأ تصدير الدمج',
        'msg.no-video': 'حمّل فيديو أولاً لحذف فترات',
        'msg.export-failed': 'فشل التصدير: {error}',
        'msg.save-failed': 'فشل الحفظ: {error}',
        'msg.merge-failed': 'فشل تصدير الدمج: {error}',
        'msg.clip-split': 'تم تقسيم المقطع إلى جزأين',
        'msg.confirm-remove-clip': 'إزالة هذا المقطع؟',
        'msg.confirm-remove-range': 'إزالة فترة الحذف هذه؟',
        'msg.undo': 'تراجع',
        'msg.redo': 'إعادة',
        'msg.nothing-to-redo': 'لا يوجد ما يمكن إعادته',
        'msg.nothing-to-undo': 'لا يوجد ما يمكن التراجع عنه',
        'msg.duration-failed': 'تعذر الحصول على المدة: {name}',
        'msg.scrub-prev-failed': 'فشل الانتقال للإطار السابق: {error}',
        'msg.scrub-next-failed': 'فشل الانتقال للإطار التالي: {error}',
        'msg.mute-failed': 'فشل كتم الصوت: {error}',
        'msg.cancel-failed': 'فشل الإلغاء: {error}',
        'msg.diagnostics-failed': 'فشل التشخيص: {error}',
        'locale.en': 'English',
        'locale.ar': 'العربية',
        'label.time': 'الوقت',
        'label.speed': 'السرعة',
        'label.subtitles': 'الترجمة',
        'label.subtitlesOff': 'إيقاف',
        'btn.loadSubtitle': 'تحميل…',
        'label.subtitleVisible': 'ظاهرة',
        'btn.apply': 'تطبيق',
        'label.hwdec': 'فك ترميز الأجهزة (hwdec)',
        'label.vo': 'مخرج الفيديو (vo)',
        'label.volume': 'الصوت',
        'label.avsync': 'مزامنة الصوت',
        'label.ranges': 'النطاقات',
        'label.avsyncMs': 'تأخير الصوت بالمللي ثانية (موجب = الصوت آخّر)',
        'label.ms': 'مللي ثانية',
        'note.avsyncPlaybackOnly': 'يُطبَّق أثناء التشغيل؛ واستخدم «تصدير مع المزامنة» لدمجه في الملف.',
        'btn.audioEarlier': 'الصوت أبكر',
        'btn.audioLater': 'الصوت آخّر',
        'btn.avsyncReset': 'إعادة ضبط',
        'title.avsync': 'إصلاح الصوت إذا كان سابقًا أو متأخرًا عن الصورة. أثناء التشغيل فقط؛ لا يُعدَّل الملف.',
        'msg.avsyncSuggestion': 'مقترح: {ms} مللي ثانية (تقديري — تحقّق بالأذن)',
        'label.in': 'بداية',
        'label.out': 'نهاية',
        'label.rangeOffset': 'الإزاحة',
        'btn.setIn': 'تعيين البداية',
        'btn.setOut': 'تعيين النهاية',
        'btn.addRange': 'إضافة نطاق',
        'btn.removeRange': 'إزالة النطاق',
        'msg.rangeNeedInOut': 'عيّن البداية والنهاية من مؤشر التشغيل أولًا.',
        'msg.rangeInvalid': 'نطاق أو إزاحة غير صالحة.',
        'msg.rangeOverlap': 'هذا النطاق يتداخل مع نطاق موجود.',
        'note.boundaryLatency': 'يحدث التبديل عند الـseek وعلى قراءة مؤشر التشغيل، لذا قد يستغرق الحد حتى ~0.5 ثانية ليُطبَّق.',
        'note.avsyncExportSmartRender': 'التصدير مع المزامنة يجبر ترميز الصوت كاملاً (إعادة ترميز); المسار الذكي غير مستخدم للتصدير مع المزامنة.',
        'label.encoder': 'المُرمِّز',
        'label.preset': 'الإعداد المسبق',
        'label.destination': 'الملف المخرج',
        'label.progress': 'التقدم',
        'label.clips': 'مقاطع',
        'status.idle': 'مستعد',
        'status.loading': 'يتم التحميل...',
        'hint.wayland': 'يُعرض الفيديو عبر mpv X11. قد يقلل الأداء عند تشغيل Wayland.',
        'modal.exportTitle': 'تصدير الفيديو',
        'hint.keys': 'مسافة: تشغيل/إيقاف • ←/→: إطار • ↑/↓: صوت • J/K/L: تنقل • O: فتح • نقر مزدوج للوقت',
        'msg.loaded': 'تم التحميل: {name}',
        'msg.load-failed': 'فشل التحميل: {error}',
        'msg.unsupported-locale': 'locale غير مدعوم',
        'msg.export-complete': 'اكتمل التصدير: {name}',
        'msg.save-complete': 'تم حفظ المشروع',
        'msg.load-complete': 'تم تحميل المشروع',
        'msg.opFailed': 'فشلت العملية: {error}',
        'msg.localeChanged': 'اللغة: {name}',
        'compat.lossless': 'نسخ مباشر ممكن',
        'compat.reencode': 'إعادة ترميز مطلوبة',
        'msg.invalid-time': 'وقت غير صالح',
        'msg.trim-applied': 'تم تطبيق القص',
        'msg.trim-reset': 'تم إعادة تعيين القص',
        'msg.out-before-in': 'نقطة النهاية يجب أن تكون بعد البداية',
        'msg.playhead-outside-clip': 'حرّك مؤشر التشغيل داخل المقطع للتقسيم',
        'msg.invalid-range': 'نطاق غير صالح',
        'msg.no-delete-ranges': 'لا توجد فترات حذف',
        'msg.no-cuts': 'لا توجد نقاط قص للمعاينة',
        'msg.export-cancelled': 'تم إلغاء التصدير',
        'msg.preview-edited': 'معاينة: مُحرَّر',
        'msg.preview-original': 'معاينة: أصلي',
        'msg.previewing-cuts': 'معاينة نقاط القص...',
        'msg.invalid-duration': 'مدة الفيديو غير صالحة',
        'btn.unmute': 'إلغاء الكتم',
        'title.toggleEditedPreview': 'تبديل معاينة المُحرَّر/الأصلي (P)',
        'title.playAroundCut': 'تشغيل 3 ثوانٍ قبل/بعد كل قطع',
        'app.title': 'FrameForge — مشغل الفيديو',
        'msg.error': 'خطأ: {error}',
        'msg.scrub-error': 'خطأ في التمرير: {error}',
        'msg.dialog-error': 'خطأ في النافذة: {error}',
        'diag.title': '=== تشخيص MPV ===',
        'diag.lastError': 'آخر خطأ: {value}',
        'diag.videoOutput': 'مخرج الفيديو (vo): {value}',
        'diag.hwDecoding': 'فك ترميز الأجهزة (hwdec): {value}',
        'diag.tracks': 'المسارات:',
        'diag.noTracks': '  (لم تُعثر على مسارات)',
        'diag.scrubLatency': 'زمن استجابة التمرير:',
        'diag.latency': '  p50: {p50}ms  p95: {p95}ms  (n={n})',
        'diag.environment': 'البيئة:',
        'diag.userAgent': '  وكيل المستخدم: {value}',
        'diag.platform': '  المنصة: {value}',
        'diag.screen': '  الشاشة: {w}x{h}',
        'diag.window': '  النافذة: {w}x{h}',
        'diag.none': '(لا شيء)',
        'diag.unknown': '(غير معروف)',
        'aria.videoPlayer': 'مشغل الفيديو',
        'aria.playVideo': 'تشغيل الفيديو',
        'aria.timelineSeek': 'البحث في المخطط الزمني',
        'aria.scrubber': 'شريط التمرير',
        'aria.projectEditor': 'محرر المشروع',
        'aria.clipList': 'قائمة المقاطع',
        'aria.mergeList': 'قائمة الدمج',
        'aria.dragDrop': 'إعادة ترتيب بالسحب والإفلات',
        'title.doubleClickTime': 'نقر مزدوج لتعديل الوقت',
        'title.scrubLatency': 'زمن استجابة التمرير p50/p95',
        'title.muteUnmute': 'كتم/إلغاء الكتم',
        'title.arabicDigits': 'أرقام عربية-هندية',
        'title.fullscreenF': 'شاشة كاملة (F)',
        'title.diagnostics': 'التشخيص',
        'title.collapseExpand': 'طي/توسيع اللوحة',
        'title.applyTrim': 'تطبيق القص',
        'title.resetTrim': 'إعادة تعيين القص',
        'title.splitAtPlayhead': 'تقسيم عند مؤشر التشغيل',
        'title.dragToReorder': 'سحب لإعادة الترتيب',
        'label.name': 'الاسم',
        'label.noClipsYet': 'لا توجد مقاطع بعد',
        'label.openVideoToStart': 'افتح فيديو لبدء التحرير',
        'label.applyGlobalToExport': 'تطبيق التأخير العام على كامل الملف المُصدَّر',
        'label.noVideosAdded': 'لم تُضف فيديوهات',
        'label.clickAddVideos': 'اضغط "إضافة فيديوهات" لاختيار الملفات',
        'label.clip': 'مقطع',
        'label.in': 'بداية',
        'label.out': 'نهاية',
        'label.timeInput': 'إدخال الوقت',
        'label.durationCounter': 'الأصلي {original} ← الناتج {output}',
        'label.splitTitle': 'تقسيم الفيديو',
        'btn.expandPanel': 'توسيع لوحة المشروع',
        'btn.collapsePanel': 'طي لوحة المشروع',
        'btn.cancelExport': 'إلغاء التصدير',
        'btn.splitExport': 'تقسيم وتصدير',
        'btn.applyTrim': 'تطبيق القص',
        'btn.resetTrim': 'إعادة تعيين القص',
        'btn.splitAtPlayhead': 'تقسيم عند مؤشر التشغيل',
        'btn.dragToReorder': 'سحب لإعادة الترتيب',
        'msg.themeError': 'خطأ في المظهر: {error}',
        'msg.enterOutputName': 'أدخل اسم المخرج',
        'msg.splitExportComplete': 'اكتمل تقسيم التصدير',
        'aria.clipSummary': 'مقطع {index}: {name}، من {start} إلى {end}',
        'encoder.copy': 'نسخ (نسخ مجرى بدون فقدان)',
        'encoder.x264': 'x264 (H.264)',
        'encoder.x265': 'x265 (H.265/HEVC)',
        'encoder.svtav1': 'SVT-AV1',
        'encoder.vaapi': 'VAAPI',
        'encoder.nvenc': 'NVENC',
        'preset.fast': 'سريع',
        'preset.medium': 'متوسط',
        'preset.slow': 'بطيء',
      }
    };

    let currentLocale = 'en';
    let currentTheme = 'system';
    let useArabicDigits = false;
    function toArabicDigits(str) {
      if (!useArabicDigits) return str;
      const map = ['٠','١','٢','٣','٤','٥','٦','٧','٨','٩'];
      return String(str).replace(/[0-9]/g, d => map[d]);
    }

    // ---- Project state ----
    let projectClips = [];
    let isMuted = false;
    const UNDO_LIMIT = 20;
    const undoStack = [];
    const redoStack = [];
    function pushUndo() {
      undoStack.push(JSON.stringify(projectClips));
      if (undoStack.length > UNDO_LIMIT) undoStack.shift();
      redoStack.length = 0;
    }
    function undo() {
      if (undoStack.length === 0) { toast(t('msg.nothing-to-undo')); return; }
      redoStack.push(JSON.stringify(projectClips));
      projectClips = JSON.parse(undoStack.pop());
      selectedClipIndex = null;
      renderClipList();
      updateCompatibility();
      toast(t('msg.undo'));
    }
    function redo() {
      if (redoStack.length === 0) { toast(t('msg.nothing-to-redo')); return; }
      undoStack.push(JSON.stringify(projectClips));
      projectClips = JSON.parse(redoStack.pop());
      selectedClipIndex = null;
      renderClipList();
      updateCompatibility();
      toast(t('msg.redo'));
    }

    function t(key, params = {}) {
      const locale = (typeof currentLocale === 'string' && STRINGS[currentLocale]) ? currentLocale : 'en';
      let str = (STRINGS[locale] && STRINGS[locale][key]) || (STRINGS.en && STRINGS.en[key]) || key;
      Object.entries(params).forEach(([k, v]) => {
        str = str.replace(new RegExp(`\\{${k}\\}`, 'g'), v);
      });
      return str;
    }

    // Localize [data-i18n*] nodes under root (document or element, incl.
    // root itself). Dynamically created nodes call this right after
    // insertion so re-renders stay localized without a full applyLanguage().
    function applyI18n(root) {
      const scope = root || document;
      const els = [];
      if (scope.nodeType === 1) els.push(scope);
      scope.querySelectorAll('[data-i18n],[data-i18n-aria],[data-i18n-title],[data-i18n-placeholder]').forEach(el => els.push(el));
      els.forEach(el => {
        if (el.hasAttribute('data-i18n')) el.textContent = t(el.getAttribute('data-i18n'));
        if (el.hasAttribute('data-i18n-aria')) el.setAttribute('aria-label', t(el.getAttribute('data-i18n-aria')));
        if (el.hasAttribute('data-i18n-title')) el.setAttribute('title', t(el.getAttribute('data-i18n-title')));
        if (el.hasAttribute('data-i18n-placeholder')) el.setAttribute('placeholder', t(el.getAttribute('data-i18n-placeholder')));
      });
    }

    function applyLanguage() {
      document.documentElement.lang = currentLocale;
      document.documentElement.dir = currentLocale === 'ar' ? 'rtl' : 'ltr';
      document.title = t('app.title');
      applyI18n(document);
      const playOverlay = document.getElementById('play-overlay');
      if (playOverlay) playOverlay.setAttribute('aria-label', t('btn.play'));
      const elsMute = document.getElementById('btn-mute');
      if (elsMute) elsMute.setAttribute('aria-label', isMuted ? t('btn.unmute') : t('btn.mute'));
      const placeholder = document.getElementById('placeholder');
      if (placeholder) {
        // Placeholder text is rendered from data-i18n spans by applyLanguage();
        // nothing extra to do here.
      }

      document.querySelectorAll('#locale-dropdown .dropdown-item').forEach(el => {
        el.setAttribute('aria-selected', el.getAttribute('data-locale') === currentLocale ? 'true' : 'false');
      });
      // Re-render dynamic lists so their translated strings update.
      try { renderClipList(); } catch (e) {}
      try { renderDeleteRanges(); } catch (e) {}
      try { renderMergeList(); } catch (e) {}
      try { renderSplitList(); } catch (e) {}
      try { updateDurationCounter(); } catch (e) {}
      try {
        const elsMute = document.getElementById('btn-mute');
        if (elsMute) elsMute.setAttribute('aria-label', isMuted ? t('btn.unmute') : t('btn.mute'));
      } catch (e) {}
      try {
        const elsPanelToggle = document.getElementById('btn-toggle-panel');
        if (elsPanelToggle) {
          const collapsed = document.getElementById('project-panel')?.classList.contains('collapsed');
          elsPanelToggle.setAttribute('aria-label', collapsed ? t('btn.expandPanel') : t('btn.collapsePanel'));
        }
      } catch (e) {}
      // Re-position the mpv child window after RTL/LTR switch so it stays
      // aligned with #video-surface when the layout flips.
      if (currentFile) scheduleSync();
    }

    function applyTheme() {
      let effective = currentTheme;
      if (currentTheme === 'system') {
        effective = window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
      }
      document.documentElement.setAttribute('data-theme', effective);
      const meta = document.getElementById('meta-theme-color');
      if (meta) meta.setAttribute('content', effective === 'light' ? '#ebe6dc' : '#0f1115');
    }

    // Follow OS theme changes live while the user is on the system theme.
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
      if (currentTheme === 'system') applyTheme();
    });

    // ============================================================
    // UI HELPERS — أدوات واجهة المستخدم الجديدة
    // ============================================================

    function setButtonLoading(button, isLoading) {
      if (!button) return;
      if (isLoading) {
        button.classList.add('loading');
        button.disabled = true;
        button.setAttribute('aria-busy', 'true');
      } else {
        button.classList.remove('loading');
        button.disabled = false;
        button.removeAttribute('aria-busy');
      }
    }

    function showSkeleton(container, count = 3) {
      if (!container) return;
      container.innerHTML = '';
      for (let i = 0; i < count; i++) {
        const skel = document.createElement('div');
        skel.className = 'skeleton';
        skel.style.height = '48px';
        skel.style.width = '100%';
        container.appendChild(skel);
      }
    }

    function hideSkeleton(container) {
      if (!container) return;
      const skeletons = container.querySelectorAll('.skeleton');
      skeletons.forEach(s => s.remove());
    }

    function toast(msg, ms = 3000) {
      const el = document.getElementById('toast');
      if (!el) return;
      el.textContent = msg;
      el.setAttribute('aria-label', msg);
      el.classList.add('show');
      clearTimeout(el._toastTimer);
      el._toastTimer = setTimeout(() => {
        el.classList.remove('show');
      }, ms);
    }

    function setStatus(msg) {
      const el = document.getElementById('status');
      if (el) el.textContent = msg;
    }

    // Surface backend failures that used to vanish into unhandled promise
    // rejections (console-only). The status line is non-intrusive.
    function reportInvokeError(context, e) {
      console.error(context + ' failed', e);
      setStatus(t('msg.opFailed', { error: e }));
    }

    // Escape user-controlled text (file names) before innerHTML interpolation.
    function escHtml(s) {
      return String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
    }

    function fmtTime(s) {
      if (!isFinite(s) || s < 0) s = 0;
      const totalSeconds = Math.round(s * 1000) / 1000;
      const h = Math.floor(totalSeconds / 3600);
      const m = Math.floor((totalSeconds % 3600) / 60);
      const sec = totalSeconds % 60;
      const secStr = sec.toFixed(3).padStart(6, '0');
      if (h > 0) return toArabicDigits(`${h}:${String(m).padStart(2, '0')}:${secStr}`);
      return toArabicDigits(`${m}:${secStr}`);
    }

    function updateTimeline() {
      const elsTimelineProgress = document.getElementById('timeline-progress');
      const elsTimelineThumb = document.getElementById('timeline-thumb');
      if (!elsTimelineProgress || !elsTimelineThumb) return;
      const t = getDisplayTime();
      const pct = duration > 0 ? ((t / duration) * 100) : 0;
      const rtl = document.documentElement.dir === 'rtl';
      const clamped = Math.max(0, Math.min(100, pct));
      elsTimelineProgress.style.width = `${clamped}%`;
      if (rtl) {
        elsTimelineProgress.style.marginLeft = 'auto';
        elsTimelineProgress.style.marginRight = '0';
        elsTimelineThumb.style.right = `${clamped}%`;
        elsTimelineThumb.style.left = 'auto';
        if (elsTimelineThumb) elsTimelineThumb.style.transform = 'translate(50%, -50%)';
      } else {
        elsTimelineProgress.style.marginLeft = '';
        elsTimelineProgress.style.marginRight = '';
        elsTimelineThumb.style.left = `${clamped}%`;
        elsTimelineThumb.style.right = 'auto';
        if (elsTimelineThumb) elsTimelineThumb.style.transform = 'translate(-50%, -50%)';
      }
      const elsTimelineBar = document.getElementById('timeline-bar');
      if (elsTimelineBar) elsTimelineBar.setAttribute('aria-valuenow', Math.round(pct));
    }

    // ---- State ----
    let isPlaying = false;
    let duration = 0;
    let currentFile = null;
    let currentDisplayTime = 0;
    let mpvTime = 0; // raw player time (logic only)
    let seekTargetTime = null;
    let seekLockActive = false;
    let seekLockTarget = 0;
    let seekLockUntil = 0;
    let seekLockLastMpv = null;
    let seekLockStableCount = 0;
    let seekInvokeResolved = false;
    let preSeekTime = 0;
    let prevIsPlaying = false;
    let seekChain = Promise.resolve();
    const isSeekProtected = () => seekLockActive;
    let isScrubbing = false;
    let scrubRequestId = 0;

    // Export progress / cancellation state.
    let exportInProgress = false;
    let exportProgressTimer = null;

    // ---- A/V sync (mpv audio-delay, playback only) ----
    // audioDelaySeconds is the file's GLOBAL audio-delay. syncRanges are per-range
    // ADDITIONAL offsets (no overlaps) applied only while the playhead is inside
    // [start,end). Effective = global + active_range.offset. Positive = audio is
    // heard later (use when audio leads the picture). The source file is never
    // modified. Per-file persistence (path+size+mtime) lives in Rust.
    let audioDelaySeconds = 0;
    let syncRanges = [];            // [{ start, end, offset }] seconds
    let lastAppliedDelay = null;    // last value sent to mpv (avoid redundant calls)
    const AVSYNC_STEP = 0.010;        // 10 ms per click
    const AVSYNC_STEP_LARGE = 0.100;  // 100 ms with Shift
    const AVSYNC_LIMIT = 5.0;         // clamp to ±5 s

    const clampDelay = (s) => Math.max(-AVSYNC_LIMIT, Math.min(AVSYNC_LIMIT, s));

    function updateAvsyncLabel() {
      const input = document.getElementById('avsync-input');
      if (!input) return;
      const ms = Math.round(audioDelaySeconds * 1000);
      // Don't clobber the field while the user is typing in it.
      if (document.activeElement !== input) input.value = String(ms);
    }

    // Effective delay for a raw playhead time: global + active range offset.
    function effectiveAudioDelay(t) {
      let extra = 0;
      for (const r of syncRanges) {
        if (t >= r.start && t < r.end) { extra = r.offset; break; }
      }
      return clampDelay(audioDelaySeconds + extra);
    }

    // Apply the effective delay for time t, only when it changed (or forced).
    async function applyEffectiveDelay(t, force = false) {
      const target = effectiveAudioDelay(t);
      if (!force && target === lastAppliedDelay) return;
      lastAppliedDelay = target;
      try { await invoke('player_set_audio_delay', { seconds: target }); }
      catch (e) { console.error('player_set_audio_delay failed', e); }
    }

    async function persistSync() {
      if (!currentFile) return;
      try {
        await invoke('audio_sync_set', {
          path: currentFile,
          global: audioDelaySeconds,
          ranges: syncRanges,
        });
      } catch (e) { console.error('audio_sync_set failed', e); }
    }

    // Change the GLOBAL offset (manual control). Persists and re-applies.
    async function applyGlobal(seconds, { persist = true } = {}) {
      audioDelaySeconds = clampDelay(seconds);
      updateAvsyncLabel();
      if (persist) await persistSync();
      await applyEffectiveDelay(mpvTime, true);
    }

    async function loadAudioDelayForFile() {
      audioDelaySeconds = 0;
      syncRanges = [];
      lastAppliedDelay = null;
      updateAvsyncLabel();
      renderSyncRanges();
      const fromEl = document.getElementById('sync-from');
      const toEl = document.getElementById('sync-to');
      if (fromEl) fromEl.value = '';
      if (toEl) toEl.value = '';
      updateAvSuggestion();
      if (!currentFile) return;
      // Restore this file's persisted sync state (keyed by path+size+mtime
      // in the backend, so a replaced file never inherits stale offsets).
      // This is the read half of persistSync(); without it the stored
      // state was write-only and edits were lost on reopen.
      try {
        const saved = await invoke('audio_sync_get', { path: currentFile });
        if (saved && (saved.global || (saved.ranges && saved.ranges.length))) {
          audioDelaySeconds = clampDelay(saved.global || 0);
          syncRanges = (saved.ranges || [])
            .filter(r => r && Number.isFinite(r.start) && Number.isFinite(r.end)
              && Number.isFinite(r.offset) && r.end > r.start)
            .map(r => ({ start: r.start, end: r.end, offset: clampDelay(r.offset) }))
            .sort((a, b) => a.start - b.start);
          updateAvsyncLabel();
          renderSyncRanges();
        }
      } catch (e) {
        console.error('audio_sync_get failed', e);
      }
      await applyEffectiveDelay(mpvTime, true);
      updateAvSuggestion();
    }

    // Hint-only auto-detection suggestion (container stream start times).
    // Never applied silently — mpv already honors container offsets, so
    // applying this automatically could double-correct an in-sync file.
    async function updateAvSuggestion() {
      const el = document.getElementById('avsync-suggestion');
      if (!el) return;
      if (!currentFile) { el.textContent = ''; return; }
      try {
        const v = await invoke('media_detect_av_offset', { path: currentFile });
        if (typeof v === 'number' && isFinite(v) && Math.abs(v) >= 0.001) {
          el.textContent = t('msg.avsyncSuggestion', { ms: Math.round(v * 1000) });
        } else {
          el.textContent = '';
        }
      } catch (e) {
        el.textContent = '';
      }
    }

    function nudgeAudioDelay(dir, large) {
      const step = (large ? AVSYNC_STEP_LARGE : AVSYNC_STEP) * dir;
      // "Audio later" (+dir) increases the delay; "Audio earlier" (-dir) lowers it.
      applyGlobal(audioDelaySeconds + step);
    }

    // ---- Per-range additional offsets (no overlaps) ----
    function rangesOverlap(s1, e1, s2, e2) {
      return s1 < e2 && s2 < e1;
    }

    function addSyncRange() {
      const start = parseTimeInput(document.getElementById('sync-from').value);
      const end = parseTimeInput(document.getElementById('sync-to').value);
      const offsetMs = parseFloat(document.getElementById('sync-range-offset').value);
      if (start == null || end == null) { toast(t('msg.rangeInvalid')); return; }
      if (!(end > start)) { toast(t('msg.rangeInvalid')); return; }
      if (start < 0 || (duration && end > duration)) { toast(t('msg.rangeInvalid')); return; }
      if (!Number.isFinite(offsetMs)) { toast(t('msg.rangeInvalid')); return; }
      for (const r of syncRanges) {
        if (rangesOverlap(start, end, r.start, r.end)) { toast(t('msg.rangeOverlap')); return; }
      }
      syncRanges.push({ start, end, offset: clampDelay(offsetMs / 1000) });
      syncRanges.sort((a, b) => a.start - b.start);
      document.getElementById('sync-from').value = '';
      document.getElementById('sync-to').value = '';
      renderSyncRanges();
      persistSync();
      applyEffectiveDelay(mpvTime, true);
    }

    function removeSyncRange(i) {
      syncRanges.splice(i, 1);
      renderSyncRanges();
      persistSync();
      applyEffectiveDelay(mpvTime, true);
    }

    function renderSyncRanges() {
      const ul = document.getElementById('sync-ranges-list');
      if (!ul) return;
      ul.innerHTML = '';
      syncRanges.forEach((r, i) => {
        const li = document.createElement('li');
        const span = document.createElement('span');
        const ms = Math.round(r.offset * 1000);
        span.textContent = `${fmtTime(r.start)} → ${fmtTime(r.end)}  (${ms > 0 ? '+' : ''}${ms} ms)`;
        const del = document.createElement('button');
        del.className = 'icon';
        del.textContent = '✕';
        del.setAttribute('aria-label', t('btn.removeRange'));
        del.title = t('btn.removeRange');
        del.addEventListener('click', () => removeSyncRange(i));
        li.appendChild(span);
        li.appendChild(del);
        ul.appendChild(li);
      });
    }

    async function seekPlayer(seconds) {
      seekInvokeResolved = false;
      preSeekTime = mpvTime;
      try {
        await (seekChain = seekChain.then(async () => {
          await invoke('player_seek', { seconds });
          seekInvokeResolved = true;
        }));
        // Evaluate range switching at the seek destination immediately.
        applyEffectiveDelay(seconds, true);
      } catch (e) {
        console.error('player_seek failed', e);
        seekInvokeResolved = true;
      }
    }

    function getDisplayTime() {
      return seekLockActive ? seekLockTarget : currentDisplayTime;
    }

    function seekLockTimeoutMs(target) {
      const prev = seekLockActive ? seekLockTarget : currentDisplayTime;
      const distMin = Math.abs(target - prev) / 60;
      return Math.min(60000, 10000 + Math.round(distMin * 500));
    }

    function acquireSeekLock(target) {
      seekLockActive = true;
      seekLockTarget = target;
      seekLockUntil = Date.now() + seekLockTimeoutMs(target);
      seekLockLastMpv = null;
      seekLockStableCount = 0;
      seekInvokeResolved = false;
      currentDisplayTime = target;
      seekTargetTime = target;
    }

    function releaseSeekLock(actualTime, notice) {
      const hadLock = seekLockActive;
      seekLockActive = false;
      if (Number.isFinite(actualTime)) currentDisplayTime = actualTime;
      seekLockTarget = 0;
      seekLockUntil = 0;
      seekLockLastMpv = null;
      seekLockStableCount = 0;
      // notice suppressed (was blocking view)
    }

    function waitForSeekLockRelease() {
      if (!seekLockActive) return Promise.resolve();
      return new Promise((resolve) => {
        const maxWait = Math.max(0, seekLockUntil - Date.now()) + 1000;
        const timer = setTimeout(() => resolve(), maxWait);
        const poll = () => {
          if (!seekLockActive) { clearTimeout(timer); resolve(); }
          else setTimeout(poll, 100);
        };
        poll();
      });
    }

    function updateTimeDisplays() {
      const t = getDisplayTime();
      const bar = document.getElementById('timeline-bar');
      if (bar) bar.classList.toggle('seeking', seekLockActive);
      const elsTime = document.getElementById('time-display');
      if (elsTime && !isTimeEditing) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;
      const elsVideoTime = document.getElementById('video-current-time');
      if (elsVideoTime && !isTimeEditing) elsVideoTime.textContent = fmtTime(t);
      const elsDuration = document.getElementById('video-duration');
      if (elsDuration) elsDuration.textContent = fmtTime(duration);
      const elsProgressFill = document.getElementById('video-progress-fill');
      const elsProgressThumb = document.getElementById('video-progress-thumb');
      const pct = duration > 0 ? (t / duration) * 100 : 0;
      if (elsProgressFill) elsProgressFill.style.width = pct + '%';
      if (elsProgressThumb) elsProgressThumb.style.left = pct + '%';
      updateTimeline();
      // split indicator
      const splitIndicator = document.getElementById('split-indicator');
      const timelineBar = document.getElementById('timeline-bar');
      if (splitIndicator && timelineBar && duration > 0) {
        const p = (t / duration) * 100;
        const dir = document.documentElement.dir;
        if (dir === 'rtl') { splitIndicator.style.right = p + '%'; splitIndicator.style.left = 'auto'; }
        else { splitIndicator.style.left = p + '%'; splitIndicator.style.right = 'auto'; }
        splitIndicator.style.display = 'block';
      }
    }

    async function refreshState() {
      try {
        const st = await invoke('player_state');
        duration = st.duration;
        renderDeleteRangeMarkers();
        mpvTime = (typeof st.current_time === 'number' && isFinite(st.current_time)) ? st.current_time : mpvTime;
        prevIsPlaying = isPlaying;
        isPlaying = !st.paused;

        // Seek lock reconciliation (display only; logic uses mpvTime)
        if (seekLockActive) {
          const now = Date.now();
          const suspiciousZero = seekLockTarget > 0.5 && mpvTime === 0;
          const valid = Number.isFinite(mpvTime) && !suspiciousZero;
          let release = false;
          if (seekInvokeResolved && valid) {
            const sameAsPre = Math.abs(mpvTime - preSeekTime) < 0.05;
            const targetNearPre = Math.abs(seekLockTarget - preSeekTime) <= 0.35;
            if (!(sameAsPre && !targetNearPre)) {
              if (seekLockLastMpv !== null && Math.abs(mpvTime - seekLockLastMpv) < 0.05) {
                seekLockStableCount += 1;
              } else {
                seekLockStableCount = 0;
              }
              seekLockLastMpv = mpvTime;
              if (seekLockStableCount >= 1) release = true;
            }
          }
          if (!prevIsPlaying && isPlaying) release = true;
          if (now >= seekLockUntil) release = true;
          if (release) {
            const actual = valid ? mpvTime : seekLockTarget;
            const diff = valid ? Math.abs(mpvTime - seekLockTarget) : 0;
            releaseSeekLock(actual, null);
          }
        } else {
          currentDisplayTime = Number.isFinite(mpvTime) ? mpvTime : currentDisplayTime;
          seekTargetTime = null;
        }

        if (aroundCutRunning && !isPlaying && !aroundCutCancel) {
          aroundCutCancel = true;
          invoke('player_clear_window').catch(e => { console.error("player_seek failed", e); });
        }
        updateDurationCounter();
        // Preview edited: skip deleted ranges during playback (uses mpvTime, not locked target)
        if (previewEdited && isPlaying && !isScrubbing && !seekLockActive && Number.isFinite(mpvTime)) {
          for (const r of deleteRanges) {
            if (mpvTime >= r.start && mpvTime < r.end) {
              const target = r.end;
              acquireSeekLock(target);
              await seekPlayer(target);
              break;
            }
          }
        }
        const elsPlay = document.getElementById('btn-play-pause');
        if (elsPlay) elsPlay.textContent = isPlaying ? t('btn.pause') : t('btn.play');
        // All displays from getDisplayTime()
        updateTimeDisplays();
        // A/V sync: evaluate per-range offsets on raw mpvTime polling.
        // Boundary switching is therefore up to one poll (~500 ms) late; see note.
        applyEffectiveDelay(mpvTime);
        const elsPlayOverlay = document.getElementById('play-overlay');
        if (elsPlayOverlay) {
          elsPlayOverlay.classList.toggle('hidden', isPlaying);
        }
        const elsPlayIcon = document.getElementById('play-icon');
        const elsPauseIcon = document.getElementById('pause-icon');
        if (elsPlayIcon && elsPauseIcon) {
          elsPlayIcon.style.display = isPlaying ? 'none' : 'inline-flex';
          elsPauseIcon.style.display = isPlaying ? 'inline-flex' : 'none';
        }

        // Update split button enabled state for selected clip
        if (selectedClipIndex !== null) {
          const splitBtns = document.querySelectorAll('.btn-split');
          splitBtns.forEach(btn => {
            const btnIdx = parseInt(btn.dataset.clipIndex, 10);
            btn.disabled = btnIdx !== selectedClipIndex || !currentFile || !duration || seekLockActive;
          });
        }
      } catch (e) {
        setStatus(t('msg.error', { error: e }));
      }
    }

    // Confine mpv rendering to a dedicated X11 child window sized to #video-surface,
    // so video cannot cover the whole app.
    // X11 uses physical pixels; CSS getBoundingClientRect() returns CSS pixels, so
    // multiply by devicePixelRatio (e.g. 2 on HiDPI) to avoid wrong size/position.
    async function syncChildWindowGeometry() {
      if (!currentFile) return;
      const surface = document.getElementById('video-surface');
      if (!surface) return;
      const r = surface.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      const w = Math.max(1, Math.round(r.width * dpr));
      const h = Math.max(1, Math.round(r.height * dpr));
      const x = Math.round(r.x * dpr);
      const y = Math.round(r.y * dpr);
      console.log('[mpv-child] geometry rect=', { x: r.x, y: r.y, w: r.width, h: r.height },
        'dpr=', dpr, 'sending=', { x, y, w, h });
      await invoke('player_resize_child_window', {
        x, y, width: w, height: h
      }).catch(e => console.error('[mpv-child] resize failed', e));
    }

    // Throttled geometry sync via requestAnimationFrame to avoid flooding X11 calls.
    let syncRaf = 0;
    let scrubRaf = 0;
    const scheduleSync = () => {
      cancelAnimationFrame(syncRaf);
      syncRaf = requestAnimationFrame(async () => {
        syncRaf = 0;
        await syncChildWindowGeometry();
      });
    };
    const scheduleScrubPreview = (t, clientX) => {
      cancelAnimationFrame(scrubRaf);
      scrubRaf = requestAnimationFrame(async () => {
        scrubRaf = 0;
        showScrubPreview(t, clientX);
      });
    };

    async function showScrubPreview(seconds, clientX) {
      if (!currentFile) return;
      const reqId = ++scrubRequestId;
      isScrubbing = true;
      const start = performance.now();
      try {
        const result = await invoke('player_scrub_seek', { path: currentFile, seconds });
        if (reqId !== scrubRequestId) return;
        if (result.data_url) {
          const elsTimelineScrubImg = document.getElementById('timeline-scrub-img');
          const elsTimelineScrubPreview = document.getElementById('timeline-scrub-preview');
          const elsScrubPreviewImg = document.getElementById('scrub-preview-img');
          const elsScrubPreview = document.getElementById('scrub-preview');
          if (elsTimelineScrubImg) elsTimelineScrubImg.src = result.data_url;
          if (elsTimelineScrubPreview) {
            elsTimelineScrubPreview.classList.add('show');
            // Position preview near mouse cursor
            if (clientX !== undefined) {
              const maxWidth = window.innerWidth - 200;
              let left = clientX - 90; // center under cursor
              left = Math.max(10, Math.min(left, maxWidth));
              elsTimelineScrubPreview.style.left = `${left}px`;
            }
          }
          if (elsScrubPreviewImg) elsScrubPreviewImg.src = result.data_url;
          if (elsScrubPreview) elsScrubPreview.style.display = 'flex';
        }
        const elapsed = performance.now() - start;
        const latencyInfo = await invoke('scrub_latency');
        const elsLatencyBadge = document.getElementById('latency-badge');
        if (elsLatencyBadge) {
          elsLatencyBadge.textContent = `p50: ${latencyInfo.p50_ms}ms p95: ${latencyInfo.p95_ms}ms (n=${latencyInfo.count})`;
        }
      } catch (e) {
        if (reqId === scrubRequestId) setStatus(t('msg.scrub-error', { error: e }));
      } finally {
        if (reqId === scrubRequestId) isScrubbing = false;
      }
    }

    async function hideScrubPreview() {
      const elsScrubPreview = document.getElementById('scrub-preview');
      const elsTimelineScrubPreview = document.getElementById('timeline-scrub-preview');
      if (elsScrubPreview) elsScrubPreview.style.display = 'none';
      if (elsTimelineScrubPreview) elsTimelineScrubPreview.classList.remove('show');
    }

    function renderClipList() {
      const list = document.getElementById('clip-list');
      const empty = document.getElementById('clip-list-empty');
      if (!list) return;

      list.innerHTML = '';
      if (projectClips.length === 0) {
        if (empty) empty.style.display = 'block';
        return;
      }
      if (empty) empty.style.display = 'none';

      projectClips.forEach((clip, idx) => {
        const item = document.createElement('div');
        item.className = 'clip-item';
        item.setAttribute('role', 'listitem');
        item.setAttribute('aria-label', t('aria.clipSummary', { index: idx + 1, name: clip.name, start: fmtTime(clip.start), end: fmtTime(clip.end) }));
        item.setAttribute('draggable', 'true');
        item.dataset.clipIndex = idx;
        item.innerHTML = `
          <span class="clip-handle" role="button" aria-label="${t('title.dragToReorder')}" data-i18n-aria="title.dragToReorder" tabindex="0"><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="9" cy="12" r="1"/><circle cx="9" cy="5" r="1"/><circle cx="9" cy="19" r="1"/><circle cx="15" cy="12" r="1"/><circle cx="15" cy="5" r="1"/><circle cx="15" cy="19" r="1"/></svg></span>
          <span class="clip-name"><bdi>${escHtml(clip.name)}</bdi></span>
          <div class="clip-trim">
            <label data-i18n="label.in">${t('label.in')}</label>:
            <input type="text" class="trim-in" value="${fmtTime(clip.start)}" data-clip-index="${idx}" />
            <label data-i18n="label.out">${t('label.out')}</label>:
            <input type="text" class="trim-out" value="${fmtTime(clip.end)}" data-clip-index="${idx}" />
            <button class="trim-apply" data-clip-index="${idx}" aria-label="${t('title.applyTrim')}" data-i18n-aria="title.applyTrim" title="${t('title.applyTrim')}" data-i18n-title="title.applyTrim"><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 6 9 17l-5-5"/></svg></button>
            <button class="trim-reset" data-clip-index="${idx}" aria-label="${t('title.resetTrim')}" data-i18n-aria="title.resetTrim" title="${t('title.resetTrim')}" data-i18n-title="title.resetTrim"><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M21 2v6h-6"/><path d="M3 12a9 9 0 0 1 15-6.7L21 8"/><path d="M3 22v-6h6"/><path d="M21 12a9 9 0 0 1-15 6.7L3 16"/></svg></button>
          </div>
          <div class="clip-actions">
            <button class="clip-btn btn-move-up" data-clip-index="${idx}" aria-label="${t('btn.moveUp')}" ${idx === 0 ? 'disabled' : ''}><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m18 15-6-6-6 6"/></svg></button>
            <button class="clip-btn btn-move-down" data-clip-index="${idx}" aria-label="${t('btn.moveDown')}" ${idx === projectClips.length - 1 ? 'disabled' : ''}><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="m6 9 6 6 6-6"/></svg></button>
            <button class="clip-btn btn-split" data-clip-index="${idx}" title="${t('title.splitAtPlayhead')}" data-i18n-title="title.splitAtPlayhead" ${currentFile ? '' : 'disabled'}><svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M20 4L8.12 15.88M14.47 14.48L20 20M8.12 8.12L12 12"/></svg> ${t('btn.split')}</button>
            <button class="clip-btn btn-remove" data-clip-index="${idx}" aria-label="${escHtml(t('btn.remove') + ' ' + clip.name)}">${t('btn.remove')}</button>
          </div>
        `;
        applyI18n(item);
        list.appendChild(item);
      });
    }

    function moveClip(idx, direction) {
      if (idx < 0 || idx >= projectClips.length) return;
      const target = idx + direction;
      if (target < 0 || target >= projectClips.length) return;
      pushUndo();
      const [moved] = projectClips.splice(idx, 1);
      projectClips.splice(target, 0, moved);
      if (selectedClipIndex === idx) selectedClipIndex = target;
      else if (selectedClipIndex !== null) {
        if (selectedClipIndex === target) selectedClipIndex = idx;
      }
      renderClipList();
      updateCompatibility();
    }

    function removeClip(idx) {
      pushUndo();
      projectClips.splice(idx, 1);
      if (selectedClipIndex === idx) selectedClipIndex = null;
      else if (selectedClipIndex !== null && selectedClipIndex > idx) selectedClipIndex--;
      renderClipList();
      updateCompatibility();
    }

    // ============================================================
    // DRAG & DROP REORDER — سحب وترتيب المقاطع
    // ============================================================
    let draggedClipIndex = null;

    function initDragDrop() {
      const list = document.getElementById('clip-list');
      if (!list) return;

      list.addEventListener('dragstart', (e) => {
        const item = e.target.closest('.clip-item');
        if (!item) return;
        draggedClipIndex = parseInt(item.dataset.clipIndex, 10);
        item.classList.add('is-dragging');
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('text/plain', draggedClipIndex.toString());

        // Create drag ghost
        const ghost = document.createElement('div');
        ghost.id = 'drag-ghost';
        ghost.textContent = item.querySelector('.clip-name')?.textContent || t('label.clip');
        const indicator = document.getElementById('drag-indicator');
        if (indicator) {
          indicator.appendChild(ghost);
          indicator.classList.add('visible');
        }
      });

      list.addEventListener('dragend', (e) => {
        const item = e.target.closest('.clip-item');
        if (item) item.classList.remove('is-dragging');
        draggedClipIndex = null;
        const indicator = document.getElementById('drag-indicator');
        if (indicator) {
          indicator.classList.remove('visible');
          const ghost = document.getElementById('drag-ghost');
          if (ghost) ghost.remove();
        }
        // Remove drag-over from all items
        list.querySelectorAll('.clip-item').forEach(i => i.classList.remove('drag-over'));
      });

      list.addEventListener('dragover', (e) => {
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
        const item = e.target.closest('.clip-item');
        if (item && item.dataset.clipIndex != draggedClipIndex) {
          list.querySelectorAll('.clip-item').forEach(i => i.classList.remove('drag-over'));
          item.classList.add('drag-over');
        }
      });

      list.addEventListener('dragleave', (e) => {
        const item = e.target.closest('.clip-item');
        if (item) item.classList.remove('drag-over');
      });

      list.addEventListener('drop', (e) => {
        e.preventDefault();
        const targetItem = e.target.closest('.clip-item');
        if (!targetItem || draggedClipIndex === null) return;

        const targetIndex = parseInt(targetItem.dataset.clipIndex, 10);
        if (targetIndex === draggedClipIndex) {
          targetItem.classList.remove('drag-over');
          return;
        }

        // Reorder the array
        pushUndo();
        const [movedClip] = projectClips.splice(draggedClipIndex, 1);
        projectClips.splice(targetIndex, 0, movedClip);

        if (selectedClipIndex === draggedClipIndex) selectedClipIndex = targetIndex;
        else if (selectedClipIndex !== null) {
          if (selectedClipIndex > draggedClipIndex && selectedClipIndex <= targetIndex) selectedClipIndex--;
          else if (selectedClipIndex < draggedClipIndex && selectedClipIndex >= targetIndex) selectedClipIndex++;
        }

        renderClipList();
        updateCompatibility();
      });
    }

    // Trim controls — parse MM:SS to seconds
    function parseTimeToSeconds(str) {
      if (!str) return 0;
      const parts = str.split(':').map(p => parseFloat(p) || 0);
      if (parts.length === 2) return parts[0] * 60 + parts[1];
      if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2];
      return Number(str) || 0;
    }

    function parseTimeInput(str) {
      if (typeof str !== 'string') return null;
      const s = str.trim();
      if (!s) return null;
      if (s.includes(':')) {
        const parts = s.split(':').map(p => p.trim());
        if (parts.some(p => p === '' || !isFinite(Number(p)))) return null;
        return parseTimeToSeconds(s);
      }
      const n = Number(s);
      if (!isFinite(n) || n < 0) return null;
      return n;
    }

    let isTimeEditing = false;

    function beginTimeEdit(span, opts) {
      if (!span || span._timeEditing) return;
      if (!currentFile || !duration) { toast(t('msg.no-video')); return; }
      span._timeEditing = true;
      isTimeEditing = true;
      span.classList.add('time-editing');
      const originalText = span.textContent;
      const input = document.createElement('input');
      input.type = 'text';
      input.className = 'time-edit-input';
      input.value = fmtTime(currentDisplayTime);
      input.setAttribute('aria-label', t('label.timeInput'));
      span.textContent = '';
      span.appendChild(input);
      if (opts && opts.suffix) {
        const suf = document.createElement('span');
        suf.className = 'time-edit-suffix';
        suf.textContent = opts.suffix();
        span.appendChild(suf);
      }

      let committed = false;
      const cleanup = () => {
        span._timeEditing = false;
        isTimeEditing = false;
        span.classList.remove('time-editing');
        if (span.contains(input)) span.removeChild(input);
        const suf = span.querySelector('.time-edit-suffix');
        if (suf) suf.remove();
      };

      const commit = async () => {
        if (committed) return;
        committed = true;
        const secs = parseTimeInput(input.value);
        if (secs === null) {
          toast(t('msg.invalid-time'));
          cleanup();
          span.textContent = originalText;
          await refreshState();
          return;
        }
        const clamped = Math.max(0, Math.min(duration, secs));
        currentDisplayTime = clamped;
        acquireSeekLock(clamped);
        cleanup();
        try {
          await seekPlayer(clamped);
        } catch (e) { /* ignore */ }
        await refreshState();
      };

      const cancel = async () => {
        if (committed) return;
        committed = true;
        cleanup();
        span.textContent = originalText;
        await refreshState();
      };

      input.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') { e.preventDefault(); commit(); }
        else if (e.key === 'Escape') { e.preventDefault(); cancel(); }
      });
      input.addEventListener('blur', () => {
        // Defer to allow Enter/Escape handling to set committed first
        setTimeout(() => { if (!committed) commit(); }, 0);
      });
      // focus after DOM insertion
      requestAnimationFrame(() => { input.focus(); input.select(); });
    }

    function applyTrim(clipIndex) {
      if (clipIndex < 0 || clipIndex >= projectClips.length) return;
      const list = document.getElementById('clip-list');
      if (!list) return;
      const items = list.querySelectorAll('.clip-item');
      const item = items[clipIndex];
      if (!item) return;

      const trimIn = item.querySelector('.trim-in');
      const trimOut = item.querySelector('.trim-out');
      if (!trimIn || !trimOut) return;

      const startSec = parseTimeToSeconds(trimIn.value);
      const endSec = parseTimeToSeconds(trimOut.value);

      if (endSec <= startSec) {
        toast(t('msg.out-before-in'));
        return;
      }

      pushUndo();
      projectClips[clipIndex].start = startSec;
      projectClips[clipIndex].end = endSec;
      renderClipList();
      toast(t('msg.trim-applied'));
    }

    function resetTrim(clipIndex) {
      if (clipIndex < 0 || clipIndex >= projectClips.length) return;
      // Reset to full duration (0 to duration) — we'll set end to current duration
      pushUndo();
      projectClips[clipIndex].start = 0;
      projectClips[clipIndex].end = duration || 0;
      renderClipList();
      toast(t('msg.trim-reset'));
    }

    // Trim event delegation
    document.getElementById('clip-list').addEventListener('click', (e) => {
      // Trim apply button
      const applyBtn = e.target.closest('.trim-apply');
      if (applyBtn) {
        const idx = parseInt(applyBtn.dataset.clipIndex, 10);
        applyTrim(idx);
        return;
      }

      // Trim reset button
      const resetBtn = e.target.closest('.trim-reset');
      if (resetBtn) {
        const idx = parseInt(resetBtn.dataset.clipIndex, 10);
        resetTrim(idx);
        return;
      }

      // Trim input Enter key
      const trimInput = e.target.closest('.trim-in, .trim-out');
      if (trimInput && e.key === 'Enter') {
        const idx = parseInt(trimInput.dataset.clipIndex, 10);
        applyTrim(idx);
      }
    });

    document.getElementById('clip-list').addEventListener('keydown', (e) => {
      if (e.target.matches('.trim-in, .trim-out') && e.key === 'Enter') {
        const idx = parseInt(e.target.dataset.clipIndex, 10);
        applyTrim(idx);
      }
    });

    // ============================================================
    // SPLIT CLIP — تقسيم المقطع عند موضع التشغيل الحالي
    // ============================================================
    let selectedClipIndex = null;

    function selectClip(idx) {
      if (idx < 0 || idx >= projectClips.length) return;
      selectedClipIndex = idx;
      // Update UI selection
      document.querySelectorAll('.clip-item').forEach((item, i) => {
        if (i === idx) {
          item.classList.add('is-selected');
        } else {
          item.classList.remove('is-selected');
        }
      });
      // Enable/disable split button based on selection and loaded file
      const splitBtns = document.querySelectorAll('.btn-split');
      splitBtns.forEach(btn => {
        const btnIdx = parseInt(btn.dataset.clipIndex, 10);
        btn.disabled = btnIdx !== idx || !currentFile;
      });
    }

    async function splitClip(clipIndex) {
      if (clipIndex < 0 || clipIndex >= projectClips.length) return;
      if (!currentFile || !duration) return;
      if (seekLockActive) {
        await waitForSeekLockRelease();
      }

      const clip = projectClips[clipIndex];
      const currentTime = currentDisplayTime;

      // Can only split if playhead is within the clip's range
      if (currentTime <= clip.start || currentTime >= clip.end) {
        toast(t('msg.playhead-outside-clip'));
        return;
      }

      // Create two new clips: [start, currentTime] and [currentTime, end]
      const firstClip = {
        path: clip.path,
        name: clip.name,
        start: clip.start,
        end: currentTime,
      };
      const secondClip = {
        path: clip.path,
        name: clip.name,
        start: currentTime,
        end: clip.end,
      };

      // Replace the original clip with the two new clips
      pushUndo();
      projectClips.splice(clipIndex, 1, firstClip, secondClip);

      renderClipList();
      updateCompatibility();
      toast(t('msg.clip-split'));
    }

    // Event delegation for clip list (split / remove / select)
    document.getElementById('clip-list').addEventListener('click', (e) => {
      const moveUpBtn = e.target.closest('.btn-move-up');
      if (moveUpBtn) {
        const idx = parseInt(moveUpBtn.dataset.clipIndex, 10);
        if (!isNaN(idx)) moveClip(idx, -1);
        return;
      }
      const moveDownBtn = e.target.closest('.btn-move-down');
      if (moveDownBtn) {
        const idx = parseInt(moveDownBtn.dataset.clipIndex, 10);
        if (!isNaN(idx)) moveClip(idx, 1);
        return;
      }
      const removeBtn = e.target.closest('.btn-remove');
      if (removeBtn) {
        const idx = parseInt(removeBtn.dataset.clipIndex, 10);
        if (!isNaN(idx)) removeClip(idx);
        return;
      }

      const splitBtn = e.target.closest('.btn-split');
      if (splitBtn) {
        const idx = parseInt(splitBtn.dataset.clipIndex, 10);
        if (!isNaN(idx)) {
          selectClip(idx);
          splitClip(idx);
        }
        return;
      }

      // Click on clip item to select it (not on buttons/inputs)
      const clipItem = e.target.closest('.clip-item');
      if (clipItem && !e.target.closest('button') && !e.target.closest('input')) {
        const idx = parseInt(clipItem.dataset.clipIndex, 10);
        if (!isNaN(idx)) selectClip(idx);
      }
    });

    async function updateCompatibility() {
      if (projectClips.length === 0) {
        const badge = document.getElementById('compatibility-badge');
        if (badge) badge.style.display = 'none';
        return;
      }
      try {
        const paths = projectClips.map(c => c.path);
        const info = await invoke('project_compatibility', { clipPaths: paths });
        const badge = document.getElementById('compatibility-badge');
        const text = document.getElementById('compat-badge-text');
        const reason = document.getElementById('compat-badge-reason');
        if (badge && text) {
          badge.style.display = 'block';
          badge.className = info.lossless_possible ? 'compat-good' : 'compat-bad';
          text.textContent = t(info.lossless_possible ? 'compat.lossless' : 'compat.reencode');
          if (reason) reason.textContent = info.reasons.join('; ') || info.alternative;
        }
      } catch (e) {
        // Ignore compatibility errors
      }
    }

    async function saveProject() {
      const btn = document.getElementById('btn-save-project');
      setButtonLoading(btn, true);
      try {
        const path = await invoke('save_project_dialog');
        if (!path) return; // user cancelled the dialog
        const edl = {
          version: 1,
          clips: projectClips.map((c, i) => ({
            id: i,
            path: c.path,
            segments: (c.segments && c.segments.length)
              ? c.segments.map(sg => ({ start: sg.start, end: sg.end }))
              : [{ start: c.start, end: c.end }],
          })),
          tracks: [
            { kind: 'video', enabled: true, index: 0 },
            { kind: 'audio', enabled: true, index: 1 },
          ],
          export: {
            mode: 'stream-copy',
            preset: 'fast',
            container: 'mp4',
            destination: path,
          },
        };
        // Full-fidelity project file: the EDL alone cannot carry the UI
        // state (delete ranges, A/V sync, merge list, split segments,
        // export prefs), which the old format silently dropped on save.
        const projectFile = {
          format: 'frameforge-project',
          version: 2,
          edl: edl,
          ui: {
            deleteRanges: deleteRanges.map(r => ({ start: r.start, end: r.end })),
            syncFile: currentFile,
            sync: {
              global: audioDelaySeconds,
              ranges: syncRanges.map(r => ({ start: r.start, end: r.end, offset: r.offset })),
            },
            mergeClips: mergeClips.map(c => ({ path: c.path, name: c.name, duration: c.duration || 0 })),
            splitSegments: splitSegments.map(sp => ({ start: sp.start, end: sp.end, name: sp.name })),
            previewEdited: previewEdited,
            encoderPref: document.getElementById('export-encoder')?.value || null,
            qualityPreset: document.getElementById('export-preset')?.value || null,
          },
        };
        const edlJson = JSON.stringify(projectFile, null, 2);
        await invoke('project_save', { edlJson: edlJson, path });
        toast(t('msg.save-complete'));
      } catch (e) {
        toast(t('msg.save-failed', { error: e }));
      } finally {
        setButtonLoading(btn, false);
      }
    }

    async function loadProject() {
      const btn = document.getElementById('btn-load-project');
      setButtonLoading(btn, true);
      try {
        const path = await invoke('load_project_dialog');
        if (!path) return; // user cancelled the dialog
        const edlJson = await invoke('project_load', { path });
        const parsed = JSON.parse(edlJson);
        // v2 files wrap the EDL with UI state; bare EDLs are legacy v1.
        const edl = parsed.edl || parsed;
        const ui = parsed.ui || {};
        projectClips = [];
        for (const c of (edl.clips || [])) {
          const name = c.path.split('/').pop() || c.path.split('\\').pop();
          const segs = (c.segments && c.segments.length) ? c.segments : [{ start: 0, end: 0 }];
          for (const sg of segs) {
            projectClips.push({ path: c.path, name, start: sg.start ?? 0, end: sg.end ?? 0 });
          }
        }
        renderClipList();
        // Restore UI state saved with the project (delete ranges, sync,
        // merge list, split segments, export prefs).
        if (Array.isArray(ui.deleteRanges)) {
          deleteRanges = ui.deleteRanges
            .filter(r => r && Number.isFinite(r.start) && Number.isFinite(r.end) && r.end > r.start)
            .map(r => ({ start: r.start, end: r.end }));
          renderDeleteRanges();
        }
        if (ui.sync && Number.isFinite(ui.sync.global)) {
          audioDelaySeconds = clampDelay(ui.sync.global || 0);
          syncRanges = (ui.sync.ranges || [])
            .filter(r => r && Number.isFinite(r.start) && Number.isFinite(r.end) && Number.isFinite(r.offset) && r.end > r.start)
            .map(r => ({ start: r.start, end: r.end, offset: clampDelay(r.offset) }))
            .sort((a, b) => a.start - b.start);
          updateAvsyncLabel();
          renderSyncRanges();
          if (ui.syncFile && ui.syncFile === currentFile) {
            await applyEffectiveDelay(mpvTime, true);
          }
          if (ui.syncFile) {
            try {
              await invoke('audio_sync_set', {
                path: ui.syncFile,
                global: audioDelaySeconds,
                ranges: syncRanges,
              });
            } catch (e) { /* file unavailable on this machine — UI state still restored */ }
          }
        }
        if (Array.isArray(ui.mergeClips)) {
          mergeClips = ui.mergeClips
            .filter(c => c && typeof c.path === 'string')
            .map(c => ({ path: c.path, name: c.name || c.path.split('/').pop() || c.path, duration: c.duration || 0 }));
          renderMergeList();
        }
        if (Array.isArray(ui.splitSegments)) {
          splitSegments = ui.splitSegments
            .filter(sp => sp && Number.isFinite(sp.start) && Number.isFinite(sp.end))
            .map(sp => ({ start: sp.start, end: sp.end, name: sp.name || '' }));
          renderSplitList();
        }
        if (typeof ui.previewEdited === 'boolean' && ui.previewEdited !== previewEdited) {
          previewEdited = ui.previewEdited;
          const btn = document.getElementById('btn-preview-edit');
          if (btn) {
            btn.classList.toggle('active', previewEdited);
            btn.setAttribute('aria-pressed', String(previewEdited));
          }
        }
        if (ui.encoderPref) {
          const sel = document.getElementById('export-encoder');
          if (sel) sel.value = ui.encoderPref;
        }
        if (ui.qualityPreset) {
          const sel = document.getElementById('export-preset');
          if (sel) sel.value = ui.qualityPreset;
        }
        await updateCompatibility();
        toast(t('msg.load-complete'));
      } catch (e) {
        toast(t('msg.load-failed', { error: e }));
      } finally {
        setButtonLoading(btn, false);
      }
    }

    // ---- Export progress / cancellation helpers ----

    function setExportBusy(busy) {
      exportInProgress = busy;
      const btn = document.getElementById('btn-export');
      const prog = document.getElementById('export-progress');
      const cancelBtn = document.getElementById('export-cancel-btn');
      if (btn) btn.disabled = busy;
      if (prog) prog.style.display = busy ? 'block' : 'none';
      if (cancelBtn) cancelBtn.style.display = busy ? 'inline' : 'none';
      if (prog) prog.value = 0;
      if (prog) prog.removeAttribute('aria-valuenow');
    }

    function startExportPoll() {
      stopExportPoll();
      exportProgressTimer = setInterval(pollExportProgress, 200);
      pollExportProgress();
    }

    function stopExportPoll() {
      if (exportProgressTimer) {
        clearInterval(exportProgressTimer);
        exportProgressTimer = null;
      }
    }

    // Encoder actually used by the last export (hardware prefs can fall back to
    // software), or null when unavailable.
    async function exportEncoderLabel() {
      try {
        const info = await invoke('project_export_encoder');
        return info || null;
      } catch (e) {
        return null;
      }
    }

    async function pollExportProgress() {
      if (!exportInProgress) return;
      try {
        const p = await invoke('project_export_progress');
        const prog = document.getElementById('export-progress');
        if (prog) {
          prog.value = Math.max(0, Math.min(1, p)) * 100;
          prog.setAttribute('aria-valuenow', Math.round(prog.value));
        }
        if (p >= 1.0) {
          stopExportPoll();
        }
      } catch (e) {
        // Progress polling failure is non-fatal; runExport owns error reporting.
      }
    }

    /**
     * Run the export against an already-chosen destination.
     * Shows a live progress bar while the backend command runs.
     */
    async function runExport(dest) {
      if (exportInProgress) return;
      const encoder = document.getElementById('export-encoder').value || 'x264';
      const preset = document.getElementById('export-preset').value || 'fast';

      setExportBusy(true);
      startExportPoll();

      try {
        const edl = {
          version: 1,
          clips: projectClips.map((c, i) => ({
            id: i,
            path: c.path,
            segments: [{ start: c.start, end: c.end }],
          })),
          tracks: [
            { kind: 'video', enabled: true, index: 0 },
            { kind: 'audio', enabled: true, index: 1 },
          ],
          export: {
            mode: (encoder === 'copy' ? 'stream-copy' : 'reencode'),
            preset: preset,
            container: 'mp4',
            destination: dest,
          },
        };
        const edlJson = JSON.stringify(edl);

        await invoke('project_export', {
          edlJson: edlJson,
          outputPath: dest,
          encoderPref: encoder,
          qualityPreset: preset,
        });

        // Command resolved successfully; ensure progress reads 100%.
        stopExportPoll();
        const prog = document.getElementById('export-progress');
        if (prog) {
          prog.value = 100;
          prog.setAttribute('aria-valuenow', 100);
        }
        const name = document.getElementById('export-dest').value || dest;
        const encoder = await exportEncoderLabel();
        toast(t('msg.export-complete', { name }) + (encoder ? ' \u2022 ' + encoder : ''));
      } catch (e) {
        stopExportPoll();
        toast(t('msg.export-failed', { error: e }));
      } finally {
        setExportBusy(false);
      }
    }

    // Resolve the export destination: a non-empty typed path in the
    // destination field wins; otherwise fall back to the native save
    // dialog. Returns null when the user cancels the dialog.
    async function resolveExportDest() {
      const typed = document.getElementById('export-dest')?.value?.trim();
      if (typed) return typed;
      let dest = null;
      try { dest = await invoke('save_file_dialog'); }
      catch (e) { reportInvokeError('save_file_dialog', e); return null; }
      if (dest) {
        const destInput = document.getElementById('export-dest');
        if (destInput) destInput.value = dest;
      }
      return dest;
    }

    async function doExport() {
      if (exportInProgress) return;
      const dest = await resolveExportDest();
      if (!dest) return; // user cancelled the dialog
      await runExport(dest);
    }

    // Export with the audio-sync plan baked into the file (global + ranges).
    async function runExportWithSync(dest) {
      if (exportInProgress) return;
      if (!currentFile) { toast(t('msg.no-video')); return; }
      const encoder = document.getElementById('export-encoder').value || 'x264';
      const preset = document.getElementById('export-preset').value || 'fast';

      setExportBusy(true);
      startExportPoll();

      try {
        const edl = {
          version: 1,
          clips: projectClips.map((c, i) => ({
            id: i,
            path: c.path,
            segments: [{ start: c.start, end: c.end }],
          })),
          tracks: [
            { kind: 'video', enabled: true, index: 0 },
            { kind: 'audio', enabled: true, index: 1 },
          ],
          export: {
            mode: 'reencode',
            preset: preset,
            container: 'mp4',
            destination: dest,
          },
        };
        const edlJson = JSON.stringify(edl);

        await invoke('project_export_with_sync', {
          edlJson: edlJson,
          outputPath: dest,
          encoderPref: encoder,
          qualityPreset: preset,
          syncGlobal: document.getElementById('export-sync-apply-global')?.checked ? audioDelaySeconds : 0,
          applyGlobalToExport: document.getElementById('export-sync-apply-global')?.checked,
          syncRanges: syncRanges.map(r => ({ start: r.start, end: r.end, offset: r.offset })),
        });

        stopExportPoll();
        const prog = document.getElementById('export-progress');
        if (prog) { prog.value = 100; prog.setAttribute('aria-valuenow', 100); }
        const name = document.getElementById('export-dest').value || dest;
        const enc = await exportEncoderLabel();
        toast(t('msg.export-complete', { name }) + (enc ? ' \u2022 ' + enc : ''));
      } catch (e) {
        stopExportPoll();
        toast(t('msg.export-failed', { error: e }));
      } finally {
        setExportBusy(false);
      }
    }

    async function doExportWithSync() {
      if (exportInProgress) return;
      if (!currentFile) { toast(t('msg.no-video')); return; }
      const dest = await resolveExportDest();
      if (!dest) return;
      await runExportWithSync(dest);
    }

    async function init() {
      // Locale
      const localeInfo = await invoke('locale_get');
      currentLocale = localeInfo.current;
      applyLanguage();

      // Theme
      const themeInfo = await invoke('theme_get');
      currentTheme = themeInfo.current;
      applyTheme();

      // Detect Wayland session and show hint only when relevant
      try {
        const isWayland = await invoke('player_is_wayland');
        const hint = document.getElementById('wayland-hint');
        if (hint) hint.style.display = isWayland ? 'block' : 'none';
      } catch (e) { /* player_is_wayland unavailable — leave hint hidden */ }

      // Locale dropdown
      const elsLocaleBtn = document.getElementById('btn-locale');
      const elsLocaleDropdown = document.getElementById('locale-dropdown');
      const localeItems = Array.from(elsLocaleDropdown.querySelectorAll('.dropdown-item'));
      localeItems.forEach(it => it.setAttribute('tabindex', '-1'));

      function openLocaleDropdown(focusIndex = 0) {
        if (elsLocaleDropdown.classList.contains('show')) return;
        elsLocaleDropdown.classList.add('show');
        // The video is a native X11 child window painted above the WebView:
        // hide it so the menu is not drawn behind the video.
        invoke('player_set_child_window_visible', { visible: false }).catch(e => { console.error("player_set_child_window_visible failed", e); });
        placeDropdown(elsLocaleBtn, elsLocaleDropdown);
        const idx = Math.max(0, Math.min(focusIndex, localeItems.length - 1));
        requestAnimationFrame(() => localeItems[idx]?.focus());
      }
      function closeLocaleDropdown(returnFocus = true) {
        elsLocaleDropdown.classList.remove('show');
        invoke('player_set_child_window_visible', { visible: true }).catch(e => { console.error("player_set_child_window_visible failed", e); });
        if (returnFocus) elsLocaleBtn.focus();
      }

      elsLocaleBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        if (elsLocaleDropdown.classList.contains('show')) closeLocaleDropdown(false);
        else openLocaleDropdown(0);
      });
      elsLocaleBtn.addEventListener('keydown', (e) => {
        if (e.key === 'ArrowDown' || e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          openLocaleDropdown(0);
        } else if (e.key === 'ArrowUp') {
          e.preventDefault();
          openLocaleDropdown(localeItems.length - 1);
        }
      });

      async function selectLocale(item) {
        const loc = item.getAttribute('data-locale');
        try {
          const info = await invoke('locale_set', { locale: loc });
          currentLocale = info.current;
          applyLanguage();
          closeLocaleDropdown(true);
          toast(t('msg.localeChanged', { name: loc }));
        } catch (e) { toast(t('msg.unsupported-locale')); }
      }

      localeItems.forEach((item, idx) => {
        item.addEventListener('click', () => selectLocale(item));
        item.addEventListener('keydown', (e) => {
          if (e.key === 'ArrowDown') {
            e.preventDefault();
            localeItems[(idx + 1) % localeItems.length].focus();
          } else if (e.key === 'ArrowUp') {
            e.preventDefault();
            localeItems[(idx - 1 + localeItems.length) % localeItems.length].focus();
          } else if (e.key === 'Home') {
            e.preventDefault();
            localeItems[0].focus();
          } else if (e.key === 'End') {
            e.preventDefault();
            localeItems[localeItems.length - 1].focus();
          } else if (e.key === 'Enter' || e.key === ' ') {
            e.preventDefault();
            selectLocale(item);
          } else if (e.key === 'Escape') {
            e.preventDefault();
            closeLocaleDropdown(true);
          } else if (e.key === 'Tab') {
            closeLocaleDropdown(false);
          }
        });
      });

      document.addEventListener('click', (e) => {
        if (!elsLocaleBtn.contains(e.target) && !elsLocaleDropdown.contains(e.target)) {
          closeLocaleDropdown(false);
        }
      });
      document.addEventListener('keydown', (e) => {
        if (e.key === 'Escape' && elsLocaleDropdown.classList.contains('show')) {
          closeLocaleDropdown(true);
        }
      });
      // Never leave the video hidden if the menu is open and focus is lost.
      window.addEventListener('blur', () => {
        if (elsLocaleDropdown.classList.contains('show')) closeLocaleDropdown(false);
      });

      // Theme toggle
      const elsThemeBtn = document.getElementById('btn-theme');
      elsThemeBtn.addEventListener('click', async () => {
        const order = ['system', 'light', 'dark'];
        const idx = order.indexOf(currentTheme);
        const next = order[(idx + 1) % order.length];
        try {
          const info = await invoke('theme_set', { theme: next });
          currentTheme = info.current;
          applyTheme();
        } catch (e) { setStatus(t('msg.themeError', { error: e })); }
      });

      // Arabic-Indic digits toggle
      const elsDigits = document.getElementById('btn-digits');
      if (elsDigits) {
        elsDigits.addEventListener('click', () => {
          useArabicDigits = !useArabicDigits;
          elsDigits.textContent = useArabicDigits ? '١٢٣' : '123';
          refreshState();
          renderClipList();
          renderDeleteRanges();
        });
      }

      // Open file
      const elsOpen = document.getElementById('btn-open');
      elsOpen.addEventListener('click', async () => {
        try {
          const path = await invoke('open_file_dialog');
          if (!path) return;
          currentFile = path;
          setStatus(t('status.loading'));
          try {
            // Size the mpv child window to #video-surface BEFORE load so mpv
            // draws into a correctly-sized window (avoids audio-only / black video).
            await syncChildWindowGeometry();
            const clipListEl = document.getElementById('clip-list');
            if (clipListEl) showSkeleton(clipListEl, 1);
            await invoke('player_load', { src: path });
            // Re-apply geometry after load (mpv may have reset sizing)
            await syncChildWindowGeometry();
            // Small delay then ensure no fullscreen and re-apply geometry once mpv is ready
            setTimeout(async () => {
                try { await invoke('player_set_fullscreen', { fullscreen: false }); } catch (err) { reportInvokeError('player_set_fullscreen', err); }
                await syncChildWindowGeometry();
            }, 1000);
const elsPlaceholder = document.getElementById('placeholder');
            if (elsPlaceholder) elsPlaceholder.style.display = 'none';
            const elsPlay = document.getElementById('btn-play-pause');
            const elsSpeed = document.getElementById('speed-select');
            const elsVolume = document.getElementById('volume-bar');
            const elsFullscreen = document.getElementById('btn-fullscreen');
            const elsMuteBtn = document.getElementById('btn-mute');
            const elsScrubPrevBtn = document.getElementById('btn-scrub-prev');
            const elsScrubNextBtn = document.getElementById('btn-scrub-next');
            if (elsPlay) elsPlay.disabled = false;
            if (elsSpeed) elsSpeed.disabled = false;
            if (elsVolume) elsVolume.disabled = false;
            if (elsMuteBtn) elsMuteBtn.disabled = false;
            if (elsScrubPrevBtn) elsScrubPrevBtn.disabled = false;
            if (elsScrubNextBtn) elsScrubNextBtn.disabled = false;
            if (elsFullscreen) elsFullscreen.disabled = false;
            const elsAvEarlier = document.getElementById('btn-audio-earlier');
            const elsAvLater = document.getElementById('btn-audio-later');
            const elsAvReset = document.getElementById('btn-avsync-reset');
            const elsAvInput = document.getElementById('avsync-input');
            if (elsAvEarlier) elsAvEarlier.disabled = false;
            if (elsAvLater) elsAvLater.disabled = false;
            if (elsAvReset) elsAvReset.disabled = false;
            if (elsAvInput) elsAvInput.disabled = false;
            if (elsSubSelect) elsSubSelect.disabled = false;
            if (elsSubVisible) elsSubVisible.disabled = false;
            if (elsSubDelay) elsSubDelay.disabled = false;
            const btnSubLoad = document.getElementById('btn-subtitle-load');
            if (btnSubLoad) btnSubLoad.disabled = false;
            const btnSubDelay = document.getElementById('btn-subtitle-delay');
            if (btnSubDelay) btnSubDelay.disabled = false;
            refreshSubtitleTracks();
            const elsExportWithSync = document.getElementById('btn-export-with-sync');
            if (elsExportWithSync) elsExportWithSync.disabled = false;

            const error = await invoke('player_get_last_error');
            if (error) {
              setStatus(t('msg.load-failed', { error }));
              toast(t('msg.load-failed', { error }));
            } else {
              setStatus(t('msg.loaded', { name: path.split('/').pop() }));
              toast(t('msg.loaded', { name: path.split('/').pop() }));
              await refreshState();
              // Layout is settled now; size the child window to #video-surface.
              scheduleSync();
              const elsDiagnosticsBtn = document.getElementById('btn-diagnostics');
              if (elsDiagnosticsBtn) elsDiagnosticsBtn.disabled = false;

              const name = path.split('/').pop() || path.split('\\').pop();
               projectClips.push({ path, name, start: 0, end: duration || 0 });
               deleteRanges.length = 0;
               renderDeleteRanges();
               renderClipList();
               await updateCompatibility();
                // Restore this file's saved A/V sync state (if any).
                 await loadAudioDelayForFile();
             }
          } catch (err) {
            setStatus(t('msg.load-failed', { error: err }));
            toast(t('msg.load-failed', { error: err }));
          }
        } catch (e) { setStatus(t('msg.dialog-error', { error: e })); }
      });

      // Play / pause
      const elsPlay = document.getElementById('btn-play-pause');
      elsPlay.addEventListener('click', async () => {
        try { await invoke('player_play_pause'); await refreshState(); }
        catch (e) { reportInvokeError('player_play_pause', e); }
      });

      // Scrub previous frame (precision frame-accurate)
      const elsScrubPrev = document.getElementById('btn-scrub-prev');
      elsScrubPrev.addEventListener('click', async () => {
        if (!currentFile) return;
        try {
          const result = await invoke('player_scrub_prev_frame', { path: currentFile, seconds: currentDisplayTime });
          if (result && result.data_url) {
            const elsScrubPreviewImg = document.getElementById('scrub-preview-img');
            const elsScrubPreview = document.getElementById('scrub-preview');
            if (elsScrubPreviewImg) elsScrubPreviewImg.src = result.data_url;
            if (elsScrubPreview) elsScrubPreview.style.display = 'flex';
            if (result.pts_seconds) {
              currentDisplayTime = result.pts_seconds;
              const elsTime = document.getElementById('time-display');
              if (elsTime) elsTime.textContent = `${fmtTime(currentDisplayTime)} / ${fmtTime(duration)}`;
            }
          }
          await refreshState();
        } catch (e) { toast(t('msg.scrub-prev-failed', { error: e })); }
      });

      // Scrub next frame (precision frame-accurate)
      const elsScrubNext = document.getElementById('btn-scrub-next');
      elsScrubNext.addEventListener('click', async () => {
        if (!currentFile) return;
        try {
          const result = await invoke('player_scrub_next_frame', { path: currentFile, seconds: currentDisplayTime });
          if (result && result.data_url) {
            const elsScrubPreviewImg = document.getElementById('scrub-preview-img');
            const elsScrubPreview = document.getElementById('scrub-preview');
            if (elsScrubPreviewImg) elsScrubPreviewImg.src = result.data_url;
            if (elsScrubPreview) elsScrubPreview.style.display = 'flex';
            if (result.pts_seconds) {
              currentDisplayTime = result.pts_seconds;
              const elsTime = document.getElementById('time-display');
              if (elsTime) elsTime.textContent = `${fmtTime(currentDisplayTime)} / ${fmtTime(duration)}`;
            }
          }
          await refreshState();
        } catch (e) { toast(t('msg.scrub-next-failed', { error: e })); }
      });

      // Speed
      const elsSpeed = document.getElementById('speed-select');
      elsSpeed.addEventListener('change', async (e) => {
        try { await invoke('player_set_speed', { rate: parseFloat(e.target.value) }); }
        catch (err) { reportInvokeError('player_set_speed', err); }
      });

      // Volume
      const elsVolume = document.getElementById('volume-bar');

      // Filled part of the volume slider: the stored level, or 0% while muted.
      function syncVolumeFill() {
        if (!elsVolume) return;
        const level = Math.round((parseFloat(elsVolume.value) || 0) * 100);
        elsVolume.style.setProperty('--vol-pct', `${isMuted ? 0 : level}%`);
        elsVolume.setAttribute('aria-valuetext', isMuted ? t('btn.muted') : `${level}%`);
      }
      syncVolumeFill();

      elsVolume.addEventListener('input', async (e) => {
        // Adjusting the volume while muted brings the sound back.
        if (isMuted) document.getElementById('btn-mute')?.click();
        try { await invoke('player_set_volume', { volume: parseFloat(e.target.value) }); }
        catch (err) { reportInvokeError('player_set_volume', err); }
        syncVolumeFill();
      });

      // Subtitles: track select / visibility / delay / external load.
      const elsSubSelect = document.getElementById('subtitle-select');
      const elsSubVisible = document.getElementById('subtitle-visible');
      const elsSubDelay = document.getElementById('subtitle-delay');
      async function refreshSubtitleTracks() {
        if (!elsSubSelect) return;
        try {
          const tracks = await invoke('player_get_tracks');
          const subs = (tracks || []).filter(tr => tr.kind === 'subtitle');
          elsSubSelect.innerHTML = '';
          const off = document.createElement('option');
          off.value = '';
          off.textContent = t('label.subtitlesOff');
          elsSubSelect.appendChild(off);
          let selectedVal = '';
          for (const tr of subs) {
            const opt = document.createElement('option');
            opt.value = String(tr.index);
            opt.textContent = tr.title || tr.lang || ('#' + tr.index);
            elsSubSelect.appendChild(opt);
            if (tr.selected) selectedVal = String(tr.index);
          }
          elsSubSelect.value = selectedVal;
        } catch (e) { console.error('player_get_tracks failed', e); }
      }
      elsSubSelect?.addEventListener('change', async () => {
        try {
          if (elsSubSelect.value === '') await invoke('player_disable_subtitles');
          else await invoke('player_select_subtitle_track', { index: parseInt(elsSubSelect.value, 10) });
        } catch (e) { reportInvokeError('subtitle track select', e); }
      });
      elsSubVisible?.addEventListener('change', async () => {
        try { await invoke('player_set_subtitle_visibility', { visible: elsSubVisible.checked }); }
        catch (e) { reportInvokeError('player_set_subtitle_visibility', e); }
      });
      document.getElementById('btn-subtitle-delay')?.addEventListener('click', async () => {
        const v = parseFloat(elsSubDelay?.value);
        if (!Number.isFinite(v)) { toast(t('msg.invalid-range')); return; }
        try { await invoke('player_set_subtitle_delay', { seconds: v }); }
        catch (e) { reportInvokeError('player_set_subtitle_delay', e); }
      });
      document.getElementById('btn-subtitle-load')?.addEventListener('click', async () => {
        try {
          const path = await invoke('open_subtitle_dialog');
          if (!path) return;
          await invoke('player_load_subtitle', { path });
          await refreshSubtitleTracks();
        } catch (e) { reportInvokeError('player_load_subtitle', e); }
      });

      // A/V sync (audio-delay, playback only). Effect-labelled: "earlier" and
      // "later" describe what the user hears, not the sign of the value.
      const elsAvEarlier = document.getElementById('btn-audio-earlier');
      const elsAvLater = document.getElementById('btn-audio-later');
      const elsAvReset = document.getElementById('btn-avsync-reset');
      const elsAvInput = document.getElementById('avsync-input');
      if (elsAvEarlier) elsAvEarlier.addEventListener('click', (e) => nudgeAudioDelay(-1, e.shiftKey));
      if (elsAvLater) elsAvLater.addEventListener('click', (e) => nudgeAudioDelay(1, e.shiftKey));
      if (elsAvReset) elsAvReset.addEventListener('click', async () => {
        audioDelaySeconds = 0;
        syncRanges = [];
        lastAppliedDelay = null;
        updateAvsyncLabel();
        renderSyncRanges();
        if (currentFile) await persistSync();
        await applyEffectiveDelay(mpvTime, true);
      });
      if (elsAvInput) elsAvInput.addEventListener('change', () => {
        const ms = parseFloat(elsAvInput.value);
        if (Number.isFinite(ms)) applyGlobal(ms / 1000);
        else updateAvsyncLabel();
      });
      const elsExportWithSync = document.getElementById('btn-export-with-sync');
      if (elsExportWithSync) elsExportWithSync.addEventListener('click', () => {
        doExportWithSync();
      });
      const elsSyncAdd = document.getElementById('btn-sync-add-range');
      if (elsSyncAdd) elsSyncAdd.addEventListener('click', () => addSyncRange());

      // Mute toggle
      const elsMute = document.getElementById('btn-mute');
      elsMute.addEventListener('click', async () => {
        isMuted = !isMuted;
        try {
          await invoke('player_set_muted', { muted: isMuted });
          elsMute.innerHTML = isMuted
            ? '<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M11 5L6 9H2v6h4l5 4V5z"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07"/></svg>'
            : '<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M11 5L6 9H2v6h4l5 4V5z"/><line x1="23" y1="9" x2="17" y2="15"/><line x1="17" y1="9" x2="23" y2="15"/></svg>';
          elsMute.setAttribute('aria-label', isMuted ? t('btn.unmute') : t('btn.mute'));
          const elsVolumeRow = document.getElementById('volume-row');
          if (elsVolumeRow) elsVolumeRow.classList.toggle('is-muted', isMuted);
          syncVolumeFill();
        } catch (e) { toast(t('msg.mute-failed', { error: e })); }
      });

      // Double-click time to edit
      const elsTimeDisplayEdit = document.getElementById('time-display');
      if (elsTimeDisplayEdit) {
        elsTimeDisplayEdit.addEventListener('dblclick', (e) => {
          e.preventDefault();
          e.stopPropagation();
          beginTimeEdit(elsTimeDisplayEdit, { suffix: () => ` / ${fmtTime(duration)}` });
        });
      }
      const elsTimeLabel = document.querySelector('label[for="time-display"]');
      if (elsTimeLabel) {
        elsTimeLabel.addEventListener('dblclick', (e) => {
          e.preventDefault();
          e.stopPropagation();
          const span = document.getElementById('time-display');
          if (span) beginTimeEdit(span, { suffix: () => ` / ${fmtTime(duration)}` });
        });
      }
      const elsVideoTimeContainer = document.getElementById('video-time');
      if (elsVideoTimeContainer) {
        elsVideoTimeContainer.addEventListener('dblclick', (e) => {
          e.preventDefault();
          e.stopPropagation();
          const span = document.getElementById('video-current-time');
          if (span) beginTimeEdit(span, null);
        });
      }
      const elsVideoCurrentTimeEdit = document.getElementById('video-current-time');
      if (elsVideoCurrentTimeEdit) {
        elsVideoCurrentTimeEdit.addEventListener('dblclick', (e) => {
          e.preventDefault();
          e.stopPropagation();
          beginTimeEdit(elsVideoCurrentTimeEdit, null);
        });
      }
      // Timeline bar click
      const elsTimelineBar = document.getElementById('timeline-bar');
      elsTimelineBar.addEventListener('click', async (e) => {
        if (aroundCutRunning) { aroundCutCancel = true; invoke('player_clear_window').catch(e => { console.error("player_seek failed", e); }); }
        if (!duration) return;
        const rect = elsTimelineBar.getBoundingClientRect();
        const dir = document.documentElement.dir;
        let pct;
        if (dir === 'rtl') {
          pct = (rect.right - e.clientX) / rect.width;
        } else {
          pct = (e.clientX - rect.left) / rect.width;
        }
        pct = Math.max(0, Math.min(1, pct));
        const t = pct * duration;
        currentDisplayTime = t;
        const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;
         acquireSeekLock(t);
         await seekPlayer(t);
         await refreshState();
         updateTimeline();
         hideScrubPreview();
      });

      // Timeline keyboard support
       elsTimelineBar.addEventListener('keydown', async (e) => {
         if (!duration) return;
         const rtl = document.documentElement.dir === 'rtl';
         let t = null;
         if (e.key === 'ArrowLeft') t = rtl ? Math.min(duration, currentDisplayTime + 1) : Math.max(0, currentDisplayTime - 1);
         if (e.key === 'ArrowRight') t = rtl ? Math.max(0, currentDisplayTime - 1) : Math.min(duration, currentDisplayTime + 1);
         if (e.key === 'Home') t = 0;
         if (e.key === 'End') t = duration;
         if (t === null) {
           if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); await invoke('player_play_pause'); await refreshState(); }
           return;
         }
         e.preventDefault();
         currentDisplayTime = t;
         const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;
         acquireSeekLock(t);
         await seekPlayer(t);
         await refreshState();
         updateTimeline();
         hideScrubPreview();
       });

      // Timeline drag
      let dragStartX = 0;
      let dragStartPct = 0;
      let dragCurrentPct = 0;
      let dragActive = false;

      const startDrag = (clientX) => {
        if (!duration) return;
        dragActive = true;
        isScrubbing = true;
        const rect = elsTimelineBar.getBoundingClientRect();
        const dir = document.documentElement.dir;
        if (dir === 'rtl') {
          dragStartPct = (rect.right - clientX) / rect.width;
        } else {
          dragStartPct = (clientX - rect.left) / rect.width;
        }
        dragStartPct = Math.max(0, Math.min(1, dragStartPct));
        dragCurrentPct = dragStartPct;
        dragStartX = clientX;
        acquireSeekLock(dragStartPct * duration);
        moveTimelineHover(clientX);
      };

      const doDrag = (clientX) => {
        if (!dragActive || !duration) return;
        const rect = elsTimelineBar.getBoundingClientRect();
        const dir = document.documentElement.dir;
        let delta;
        if (dir === 'rtl') {
          delta = (dragStartX - clientX) / rect.width;
        } else {
          delta = (clientX - dragStartX) / rect.width;
        }
        let pct = dragStartPct + delta;
        pct = Math.max(0, Math.min(1, pct));
        const t = pct * duration;
        dragCurrentPct = pct;
        if (seekLockActive) {
          seekLockTarget = t;
          currentDisplayTime = t;
          seekLockUntil = Math.max(seekLockUntil, Date.now() + 1000);
          seekLockLastMpv = null;
          seekLockStableCount = 0;
        }
        const elsTime = document.getElementById('time-display');
        if (elsTime && !isTimeEditing) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;

        const elsTimelineProgress = document.getElementById('timeline-progress');
        const elsTimelineThumb = document.getElementById('timeline-thumb');
        const rtlDrag = document.documentElement.dir === 'rtl';
        if (elsTimelineProgress) {
          elsTimelineProgress.style.width = `${pct * 100}%`;
          if (rtlDrag) { elsTimelineProgress.style.marginLeft = 'auto'; elsTimelineProgress.style.marginRight = '0'; }
          else { elsTimelineProgress.style.marginLeft = ''; elsTimelineProgress.style.marginRight = ''; }
        }
        if (elsTimelineThumb) {
          if (rtlDrag) { elsTimelineThumb.style.right = `${pct * 100}%`; elsTimelineThumb.style.left = 'auto'; elsTimelineThumb.style.transform = 'translate(50%, -50%)'; }
          else { elsTimelineThumb.style.left = `${pct * 100}%`; elsTimelineThumb.style.right = 'auto'; elsTimelineThumb.style.transform = 'translate(-50%, -50%)'; }
        }
        moveTimelineHover(clientX);
      };

      const endDrag = async () => {
        if (!dragActive) return;
        dragActive = false;
        isScrubbing = false;
        
        const finalPct = dragCurrentPct;
        const t = finalPct * duration;
        currentDisplayTime = t;
        const elsTime = document.getElementById('time-display');
        if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`;
         acquireSeekLock(t);
         await seekPlayer(t);
         await refreshState();
         updateTimeline();
        
        if (!elsTimelineBar.matches(':hover')) hideTimelineHover();
        hideScrubPreview();
      };

      elsTimelineBar.addEventListener('mousedown', (e) => {
        if (e.button !== 0) return;
        startDrag(e.clientX);
        doDrag(e.clientX);
      });
      let mouseHideTimer;
      window.addEventListener('mousemove', (e) => {
        if (dragActive) doDrag(e.clientX);
        clearTimeout(mouseHideTimer);
        if (document.getElementById('app').classList.contains('is-fullscreen')) {
          showCursor();
          mouseHideTimer = setTimeout(hideCursor, 3000);
        }
      });
      window.addEventListener('mouseup', endDrag);

      elsTimelineBar.addEventListener('touchstart', (e) => {
        startDrag(e.touches[0].clientX);
        doDrag(e.touches[0].clientX);
        e.preventDefault();
      }, { passive: false });
      window.addEventListener('touchmove', (e) => {
        if (dragActive) doDrag(e.touches[0].clientX);
        e.preventDefault();
      }, { passive: false });
      window.addEventListener('touchend', endDrag);

      // Hover time readout on the timeline bar
      const elsTimelineHoverTooltip = document.getElementById('timeline-hover-tooltip');
      const elsTimelineHoverLine = document.getElementById('timeline-hover-line');
      const elsTimelineRoot = document.getElementById('timeline');

      function moveTimelineHover(clientX) {
        if (!duration || !elsTimelineHoverTooltip || !elsTimelineHoverLine || !elsTimelineRoot) return;
        const barRect = elsTimelineBar.getBoundingClientRect();
        if (barRect.width <= 0) return;
        const x = Math.max(barRect.left, Math.min(barRect.right, clientX));
        const physicalPct = (x - barRect.left) / barRect.width;
        const pct = document.documentElement.dir === 'rtl' ? 1 - physicalPct : physicalPct;
        const t = Math.max(0, Math.min(duration, pct * duration));

        elsTimelineHoverLine.style.left = `${physicalPct * 100}%`;
        elsTimelineHoverLine.classList.add('visible');

        elsTimelineHoverTooltip.textContent = fmtTime(t);
        elsTimelineHoverTooltip.classList.add('visible');
        elsTimelineHoverTooltip.setAttribute('aria-hidden', 'false');

        const rootRect = elsTimelineRoot.getBoundingClientRect();
        const half = elsTimelineHoverTooltip.offsetWidth / 2;
        const barLeft = barRect.left - rootRect.left;
        const minLeft = barLeft + half + 2;
        const maxLeft = barLeft + barRect.width - half - 2;
        const left = Math.max(minLeft, Math.min(maxLeft, x - rootRect.left));
        elsTimelineHoverTooltip.style.left = `${left}px`;
        // Sit just above the bar, fully inside the timeline strip: the video is
        // a native child window that covers anything drawn above the strip.
        const barTop = barRect.top - rootRect.top;
        const tooltipHeight = elsTimelineHoverTooltip.offsetHeight;
        elsTimelineHoverTooltip.style.top = `${Math.max(2, barTop - tooltipHeight - 2)}px`;
      }

      function hideTimelineHover() {
        if (elsTimelineHoverLine) elsTimelineHoverLine.classList.remove('visible');
        if (elsTimelineHoverTooltip) {
          elsTimelineHoverTooltip.classList.remove('visible');
          elsTimelineHoverTooltip.setAttribute('aria-hidden', 'true');
        }
      }

      elsTimelineBar.addEventListener('mousemove', (e) => {
        if (!dragActive) moveTimelineHover(e.clientX);
      });
      elsTimelineBar.addEventListener('mouseleave', () => {
        if (!dragActive) hideTimelineHover();
      });

      // Export buttons
      document.getElementById('btn-export').addEventListener('click', doExport);
      document.getElementById('btn-open-empty')?.addEventListener('click', () => document.getElementById('btn-open')?.click());
      document.getElementById('btn-undo')?.addEventListener('click', undo);
      document.getElementById('btn-redo')?.addEventListener('click', redo);
      document.getElementById('btn-save-project')?.addEventListener('click', saveProject);
      document.getElementById('btn-load-project')?.addEventListener('click', loadProject);

      // Abort an in-flight export.
      const elsExportCancel = document.getElementById('export-cancel-btn');
      if (elsExportCancel) {
        elsExportCancel.addEventListener('click', async () => {
          try {
            await invoke('project_export_cancel');
            stopExportPoll();
            setExportBusy(false);
            toast(t('msg.export-cancelled'));
          } catch (e) {
            toast(t('msg.cancel-failed', { error: e }));
          }
        });
      }

      // Fullscreen
      const elsFullscreen = document.getElementById('btn-fullscreen');
      const hideCursor = () => {
        const app = document.getElementById('app');
        if (app.classList.contains('is-fullscreen')) {
          app.classList.add('cursor-hidden');
        }
      };
      const showCursor = () => {
        document.getElementById('app').classList.remove('cursor-hidden');
      };
      
      elsFullscreen.addEventListener('click', async () => {
        let isFs;
        try { isFs = await invoke('player_toggle_fullscreen'); }
        catch (e) { reportInvokeError('player_toggle_fullscreen', e); return; }
        const app = document.getElementById('app');
        if (isFs) app.classList.add('is-fullscreen'); else app.classList.remove('is-fullscreen');
        if (isFs) {
          document.getElementById('video-surface').addEventListener('mousemove', showCursor);
          document.getElementById('video-surface')?.addEventListener('mouseleave', hideCursor);
          mouseHideTimer = setTimeout(hideCursor, 3000);
        } else {
          document.getElementById('video-surface').removeEventListener('mousemove', showCursor);
          document.getElementById('video-surface')?.removeEventListener('mouseleave', hideCursor);
          clearTimeout(mouseHideTimer);
          showCursor();
        }
      });

      // Diagnostics
      const elsDiagnosticsBtn = document.getElementById('btn-diagnostics');
      elsDiagnosticsBtn.addEventListener('click', async () => {
        try { await showDiagnostics(); }
        catch (e) { reportInvokeError('showDiagnostics', e); }
      });
      document.getElementById('diag-hwdec-select')?.addEventListener('change', async (e) => {
        try { await invoke('player_set_hwdec', { mode: e.target.value }); }
        catch (err) { reportInvokeError('player_set_hwdec', err); }
      });
      document.getElementById('diag-vo-select')?.addEventListener('change', async (e) => {
        try { await invoke('player_set_vo', { vo: e.target.value }); }
        catch (err) { reportInvokeError('player_set_vo', err); }
      });

      // Click on video: single click toggles play/pause (fullscreen via button/F key)
      document.getElementById('video-surface').addEventListener('click', async () => {
        try { await invoke('player_play_pause'); await refreshState(); }
        catch (e) { reportInvokeError('player_play_pause', e); }
      });

      // Play overlay click
      const elsPlayOverlay = document.getElementById('play-overlay');
      elsPlayOverlay.addEventListener('click', async () => {
        try { await invoke('player_play_pause'); await refreshState(); }
        catch (e) { reportInvokeError('player_play_pause', e); }
      });
      elsPlayOverlay.addEventListener('keydown', async (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          try { await invoke('player_play_pause'); await refreshState(); }
          catch (err) { reportInvokeError('player_play_pause', err); }
        }
      });

      // Click on in-video progress bar to seek
      const elsVideoProgress = document.getElementById('video-progress-bar');
      if (elsVideoProgress) {
        elsVideoProgress.addEventListener('click', async (e) => {
          if (!duration || duration <= 0) return;
          const rect = elsVideoProgress.getBoundingClientRect();
          const pct = (e.clientX - rect.left) / rect.width;
          const seconds = Math.max(0, Math.min(duration, pct * duration));
          try { await invoke('player_seek', { seconds }); await refreshState(); }
          catch (err) { reportInvokeError('player_seek', err); }
        });
        elsVideoProgress.addEventListener('keydown', async (e) => {
          if (!duration || duration <= 0) return;
          let pct = parseFloat(elsVideoProgress.getAttribute('aria-valuenow') || '0') / 100;
          if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') { e.preventDefault(); pct = Math.max(0, pct - 0.05); }
          else if (e.key === 'ArrowRight' || e.key === 'ArrowUp') { e.preventDefault(); pct = Math.min(1, pct + 0.05); }
          else if (e.key === 'Home') { e.preventDefault(); pct = 0; }
          else if (e.key === 'End') { e.preventDefault(); pct = 1; }
          else if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); try { await invoke('player_play_pause'); await refreshState(); } catch (err) { reportInvokeError('player_play_pause', err); } return; }
          else return;
           const seconds = pct * duration;
           elsVideoProgress.setAttribute('aria-valuenow', Math.round(pct * 100));
           currentDisplayTime = seconds;
           acquireSeekLock(seconds);
           await (seekChain = seekChain.then(() => invoke('player_seek', { seconds })).catch(e => { console.error('player_seek failed', e); }));
           await refreshState();
           updateTimeline();
        });
      }

      // Keyboard shortcuts
      document.addEventListener('keydown', async (e) => {
        // Don't trigger shortcuts if a button has focus (Space would trigger both click + play)
        if (document.activeElement.tagName === 'BUTTON') return;
        // Don't trigger shortcuts if an input/select is focused
        if (document.activeElement.tagName === 'INPUT' || document.activeElement.tagName === 'SELECT') return;
        // Don't double-handle arrow keys when a slider (timeline/video progress) has focus
        if (document.activeElement && (document.activeElement.getAttribute('role') === 'slider' || document.activeElement.id === 'timeline-bar' || document.activeElement.id === 'video-progress-bar')) return;
        // Don't trigger shortcuts if modifier keys are pressed
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        switch (e.key.toLowerCase()) {
          case ' ': e.preventDefault(); try { await invoke('player_play_pause'); await refreshState(); } catch (err) { reportInvokeError('player_play_pause', err); } break;
           case 'arrowleft': e.preventDefault(); { const rtl = document.documentElement.dir === 'rtl'; const t = rtl ? Math.min(duration, currentDisplayTime + 1) : Math.max(0, currentDisplayTime - 1); currentDisplayTime = t; const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`; acquireSeekLock(t); await seekPlayer(t); await refreshState(); updateTimeline(); } break;
           case 'arrowright': e.preventDefault(); { const rtl = document.documentElement.dir === 'rtl'; const t = rtl ? Math.max(0, currentDisplayTime - 1) : Math.min(duration, currentDisplayTime + 1); currentDisplayTime = t; const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`; acquireSeekLock(t); await seekPlayer(t); await refreshState(); updateTimeline(); } break;
          case 'arrowup': e.preventDefault();
            try { await invoke('player_set_volume', { volume: Math.min(1, (parseFloat(elsVolume.value) || 0) + 0.05) }); } catch (err) { reportInvokeError('player_set_volume', err); }
            const newVolUp = Math.min(1, (parseFloat(elsVolume.value) || 0) + 0.05);
            if (elsVolume) elsVolume.value = newVolUp;
            break;
          case 'arrowdown': e.preventDefault();
            try { await invoke('player_set_volume', { volume: Math.max(0, (parseFloat(elsVolume.value) || 0) - 0.05) }); } catch (err) { reportInvokeError('player_set_volume', err); }
            const newVolDown = Math.max(0, (parseFloat(elsVolume.value) || 0) - 0.05);
            if (elsVolume) elsVolume.value = newVolDown;
            break;
           case 'j': e.preventDefault(); { const t = Math.max(0, currentDisplayTime - 10); currentDisplayTime = t; const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`; acquireSeekLock(t); await seekPlayer(t); await refreshState(); updateTimeline(); } break;
          case 'k': e.preventDefault(); try { await invoke('player_play_pause'); await refreshState(); } catch (err) { reportInvokeError('player_play_pause', err); } break;
           case 'l': e.preventDefault(); { const t = Math.min(duration, currentDisplayTime + 10); currentDisplayTime = t; const elsTime = document.getElementById('time-display'); if (elsTime) elsTime.textContent = `${fmtTime(t)} / ${fmtTime(duration)}`; acquireSeekLock(t); await seekPlayer(t); await refreshState(); updateTimeline(); } break;
          case 'p': e.preventDefault(); document.getElementById('btn-preview-edit')?.click(); break;
          case 'o': e.preventDefault(); elsOpen.click(); break;
          case 'f': e.preventDefault();
            {
              let isFs;
              try { isFs = await invoke('player_toggle_fullscreen'); }
              catch (err) { reportInvokeError('player_toggle_fullscreen', err); break; }
              const app = document.getElementById('app');
              if (isFs) app.classList.add('is-fullscreen'); else app.classList.remove('is-fullscreen');
              if (app.classList.contains('is-fullscreen')) {
              document.getElementById('video-surface').addEventListener('mousemove', showCursor);
              document.getElementById('video-surface')?.addEventListener('mouseleave', hideCursor);
              mouseHideTimer = setTimeout(hideCursor, 3000);
            } else {
              document.getElementById('video-surface').removeEventListener('mousemove', showCursor);
              document.getElementById('video-surface')?.removeEventListener('mouseleave', hideCursor);
              clearTimeout(mouseHideTimer);
              showCursor();
            }
            }
            break;
          case 'escape': e.preventDefault();
            {
              await invoke('player_set_fullscreen', { fullscreen: false });
              const app = document.getElementById('app');
              app.classList.remove('is-fullscreen');
            }
            break;
        }
      });

      document.addEventListener('keydown', (e) => {
        if ((e.ctrlKey || e.metaKey) && (e.key === 'z' || e.key === 'Z') && !e.shiftKey) {
          const tag = document.activeElement?.tagName;
          if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
          e.preventDefault();
          undo();
        }
        if ((e.ctrlKey || e.metaKey) && ((e.key === 'y' || e.key === 'Y') || ((e.key === 'z' || e.key === 'Z') && e.shiftKey))) {
          const tag = document.activeElement?.tagName;
          if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
          e.preventDefault();
          redo();
        }
      });

      // Project panel tabs
      const panelTabs = Array.from(document.querySelectorAll('.panel-tab'));
      panelTabs.forEach((tab, idx) => {
        tab.addEventListener('keydown', (e) => {
          if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
            e.preventDefault();
            panelTabs[(idx + 1) % panelTabs.length].focus();
            panelTabs[(idx + 1) % panelTabs.length].click();
          } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
            e.preventDefault();
            panelTabs[(idx - 1 + panelTabs.length) % panelTabs.length].focus();
            panelTabs[(idx - 1 + panelTabs.length) % panelTabs.length].click();
          }
        });
        tab.addEventListener('click', () => {
          const target = tab.getAttribute('data-tab');
          document.querySelectorAll('.panel-tab').forEach(t => {
            t.classList.toggle('active', t === tab);
            t.setAttribute('aria-selected', String(t === tab));
          });
          document.querySelectorAll('.panel-section').forEach(sec => {
            const match = sec.getAttribute('data-tab-panel') === target;
            sec.classList.toggle('active', match);
          });
        });
      });
      // initial: ensure clips active
      document.querySelectorAll('.panel-section').forEach(sec => {
        sec.classList.toggle('active', sec.getAttribute('data-tab-panel') === 'clips');
      });

      // Skip the IPC poll while hidden (half-second state churn for nobody);
      // refresh immediately when the window becomes visible again.
      setInterval(() => { if (!document.hidden) refreshState(); }, 500);
      document.addEventListener('visibilitychange', () => {
        if (!document.hidden) refreshState();
      });

      await refreshState();
      setStatus(t('status.idle'));
      renderClipList();
      initDragDrop();
      await updateCompatibility();

      // Handle window resize — throttled via scheduleSync (requestAnimationFrame).
      window.addEventListener('resize', scheduleSync);

      // Re-apply child window geometry when entering/leaving fullscreen
      // (#video-surface bounds change when timeline/project panel are hidden).
      const appEl = document.getElementById('app');
      let appObserver = null;
      if (appEl) {
        appObserver = new MutationObserver(scheduleSync);
        appObserver.observe(appEl, { attributes: true, attributeFilter: ['class'] });
      }

      // fullscreenchange event (mpv or browser fullscreen toggle).
      document.addEventListener('fullscreenchange', () => {
        const app = document.getElementById('app');
        if (document.fullscreenElement) app.classList.add('is-fullscreen');
        else app.classList.remove('is-fullscreen');
        scheduleSync();
      });

      // ResizeObserver catches #video-surface size changes even when the window
      // itself is not resized (e.g. sidebar collapse, RTL layout switch).
      const surfaceEl = document.getElementById('video-surface');
      let surfaceObserver = null;
      if (surfaceEl) {
        surfaceObserver = new ResizeObserver(scheduleSync);
        surfaceObserver.observe(surfaceEl);
      }

      window.addEventListener('beforeunload', () => {
        if (appObserver) appObserver.disconnect();
        if (surfaceObserver) surfaceObserver.disconnect();
      });

      // Locale dropdown still needs its own debounced handler.
      if (elsLocaleDropdown && elsLocaleBtn) {
        window.addEventListener('resize', debounce(async () => {
          if (elsLocaleDropdown.classList.contains('show')) {
            placeDropdown(elsLocaleBtn, elsLocaleDropdown);
          }
        }, 100));
      }
    }

    // ---- Dropdown viewport boundary detection (auto flip) ----
    function placeDropdown(btnEl, menuEl) {
      if (!btnEl || !menuEl) return;
      const pad = 8;
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const b = btnEl.getBoundingClientRect();

      menuEl.style.display = 'block';
      menuEl.style.visibility = 'hidden';
      menuEl.style.left = '0';
      menuEl.style.top = '0';
      const m = menuEl.getBoundingClientRect();
      menuEl.style.display = '';
      menuEl.style.visibility = '';

      let top = b.bottom + pad;
      let flipV = false;
      if (top + m.height > vh - pad && b.top - m.height - pad > pad) {
        top = b.top - m.height - pad;
        flipV = true;
      }
      top = Math.max(pad, Math.min(top, vh - m.height - pad));

      let left = b.right - m.width;
      let flipH = false;
      if (left < pad && b.left + m.width <= vw - pad) {
        left = b.left;
        flipH = true;
      }
      left = Math.max(pad, Math.min(left, vw - m.width - pad));

      menuEl.style.left = left + 'px';
      menuEl.style.top = top + 'px';
      menuEl.style.right = 'auto';
      menuEl.style.bottom = 'auto';
      menuEl.style.transformOrigin = (flipH ? 'right' : 'left') + ' ' + (flipV ? 'bottom' : 'top');
    }

    function debounce(fn, delay) {
      let timeoutId;
      return (...args) => {
        clearTimeout(timeoutId);
        timeoutId = setTimeout(() => fn(...args), delay);
      };
    }

    // Panel collapse toggle (only visible on narrow layouts)
      const elsPanelToggle = document.getElementById('btn-toggle-panel');
      if (elsPanelToggle) {
        elsPanelToggle.addEventListener('click', () => {
          const panel = document.getElementById('project-panel');
          const collapsed = panel.classList.toggle('collapsed');
          panel.setAttribute('aria-expanded', !collapsed);
          elsPanelToggle.innerHTML = collapsed
            ? '<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9 6l6 6-6 6"/></svg>'
            : '<svg xmlns="http://www.w3.org/2000/svg" width="1em" height="1em" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M6 9l6 6 6-6"/></svg>';
          elsPanelToggle.setAttribute('aria-label',
            collapsed ? t('btn.expandPanel') : t('btn.collapsePanel'));
        });
      }
    

    async function showDiagnostics() {
      try {
        const [error, vo, hwdec, tracks] = await Promise.all([
          invoke('player_get_last_error'),
          invoke('player_get_vo'),
          invoke('player_get_hwdec'),
          invoke('player_get_tracks'),
        ]);

        const lines = [
          t('diag.title'),
          t('diag.lastError', { value: error || t('diag.none') }),
          t('diag.videoOutput', { value: vo || t('diag.unknown') }),
          t('diag.hwDecoding', { value: hwdec || t('diag.unknown') }),
          '',
          t('diag.tracks'),
        ];

        if (tracks && tracks.length > 0) {
          tracks.forEach(track => {
            lines.push(`  [${track.index}] ${track.kind} ${track.selected ? '★' : ' '} ${track.title || ''} ${track.lang || ''}`);
          });
        } else {
          lines.push(t('diag.noTracks'));
        }

        // Scrub latency (moved from main UI)
        try {
          const lat = await invoke('scrub_latency');
          lines.push('');
          lines.push(t('diag.scrubLatency'));
          lines.push(t('diag.latency', { p50: lat.p50_ms, p95: lat.p95_ms, n: lat.count }));
        } catch (e) { /* ignore */ }

        lines.push('');
        lines.push(t('diag.environment'));
        lines.push(t('diag.userAgent', { value: navigator.userAgent }));
        lines.push(t('diag.platform', { value: navigator.platform }));
        lines.push(t('diag.screen', { w: screen.width, h: screen.height }));
        lines.push(t('diag.window', { w: window.innerWidth, h: window.innerHeight }));

        const out = document.getElementById('diagnostics-output');
        if (out) out.textContent = lines.join('\n');
        // Reflect the live values in the hwdec/vo selectors.
        const hwdecSel = document.getElementById('diag-hwdec-select');
        if (hwdecSel && hwdec) hwdecSel.value = hwdec;
        const voSel = document.getElementById('diag-vo-select');
        if (voSel && vo) voSel.value = vo;
        const modal = document.getElementById('diagnostics-modal');
        const previouslyFocused = document.activeElement;
        if (modal) { modal.classList.add('show'); modal.removeAttribute('hidden'); }
        const closeBtn = document.getElementById('btn-close-diagnostics');
        // aria-modal promises a focus trap: cycle Tab inside the dialog and
        // return focus to the control that opened it on close.
        const focusables = () => (modal ? Array.from(modal.querySelectorAll('button:not([disabled]), select:not([disabled]), input:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])')).filter((el) => el.offsetParent !== null) : []);
        const onKey = (ev) => {
          if (ev.key === 'Escape') { close(); return; }
          if (ev.key !== 'Tab') return;
          const list = focusables();
          if (!list.length) return;
          const first = list[0]; const last = list[list.length - 1];
          if (ev.shiftKey && document.activeElement === first) { ev.preventDefault(); last.focus(); }
          else if (!ev.shiftKey && document.activeElement === last) { ev.preventDefault(); first.focus(); }
        };
        const close = () => {
          modal.classList.remove('show');
          modal.setAttribute('hidden', '');
          document.removeEventListener('keydown', onKey);
          if (previouslyFocused && typeof previouslyFocused.focus === 'function') previouslyFocused.focus();
        };
        if (closeBtn) closeBtn.focus();
        if (closeBtn) closeBtn.onclick = close;
        modal.onclick = (ev) => { if (ev.target === modal) close(); };
        document.addEventListener('keydown', onKey);
      } catch (e) {
        toast(t('msg.diagnostics-failed', { error: e }));
      }
    }

/* ============================================================
   DELETE RANGES FEATURE
   ============================================================ */
    let deleteRanges = []; // [{start, end}]
    let previewEdited = false;
    let aroundCutRunning = false;
    let aroundCutCancel = false;

    function updateDurationCounter() {
      const el = document.getElementById('duration-counter');
      if (!el) return;
      // Merge overlapping ranges so the removed time is not double-counted.
      const sorted = [...deleteRanges].sort((a, b) => (a.start || 0) - (b.start || 0));
      let removed = 0;
      let cur = null;
      for (const r of sorted) {
        const s = r.start || 0;
        const e = r.end || 0;
        if (!cur || s > cur.end) {
          if (cur) removed += Math.max(0, cur.end - cur.start);
          cur = { start: s, end: e };
        } else {
          cur.end = Math.max(cur.end, e);
        }
      }
      if (cur) removed += Math.max(0, cur.end - cur.start);
      const out = Math.max(0, (duration || 0) - removed);
      el.textContent = t('label.durationCounter', { original: fmtTime(duration || 0), output: fmtTime(out) });
    }

    const delFromInput = document.getElementById('del-from');
    const delToInput = document.getElementById('del-to');
    const delRangesList = document.getElementById('delete-ranges-list');
    const delExportBtn = document.getElementById('btn-export-deleted');

    function formatSeconds(sec) {
      const h = Math.floor(sec / 3600);
      const m = Math.floor((sec % 3600) / 60);
      const s = sec % 60;
      const whole = Math.floor(s);
      const ms = Math.round((s - whole) * 1000);
      return toArabicDigits(`${String(h).padStart(2,'0')}:${String(m).padStart(2,'0')}:${String(whole).padStart(2,'0')}.${String(ms).padStart(3,'0')}`);
    }

    function parseSeconds(str) {
      if (!str) return 0;
      const parts = str.split(':').map(p => parseFloat(p) || 0);
      if (parts.length === 3) return parts[0]*3600 + parts[1]*60 + parts[2];
      if (parts.length === 2) return parts[0]*60 + parts[1];
      return parts[0];
    }

    // Visualize deleted ranges on the timeline bar: hatched blocks in the
    // overlay layer plus edge ticks in the markers layer. Positions are
    // percentages of the *current file* duration, mirrored in RTL.
    let deleteMarkersSignature = '';
    function renderDeleteRangeMarkers() {
      const overlay = document.getElementById('deleted-overlay');
      const markers = document.getElementById('timeline-markers');
      if (!overlay || !markers) return;
      const sig = `${duration}|${deleteRanges.map(r => `${r.start}-${r.end}`).join(',')}|${document.documentElement.dir}`;
      if (sig === deleteMarkersSignature) return;
      deleteMarkersSignature = sig;
      overlay.innerHTML = '';
      markers.innerHTML = '';
      if (!duration || duration <= 0 || deleteRanges.length === 0) return;
      const rtl = document.documentElement.dir === 'rtl';
      for (const r of deleteRanges) {
        const s = Math.max(0, Math.min(100, (r.start / duration) * 100));
        const e = Math.max(s, Math.min(100, (r.end / duration) * 100));
        const w = Math.max(0, e - s);
        const block = document.createElement('div');
        block.style.cssText = `position:absolute;top:0;bottom:0;width:${w}%;` +
          `background:repeating-linear-gradient(45deg, rgba(220,60,60,0.55) 0 4px, rgba(220,60,60,0.18) 4px 8px);`;
        if (rtl) block.style.right = `${s}%`; else block.style.left = `${s}%`;
        overlay.appendChild(block);
        for (const pct of [s, e]) {
          const tick = document.createElement('div');
          tick.className = 'timeline-marker';
          tick.style.height = '8px';
          tick.style.width = '2px';
          tick.style.background = 'rgba(220,60,60,0.9)';
          tick.style.opacity = '1';
          if (rtl) tick.style.right = `${pct}%`; else tick.style.left = `${pct}%`;
          markers.appendChild(tick);
        }
      }
    }

    function renderDeleteRanges() {
      renderDeleteRangeMarkers();
      if (!delRangesList) return;
      delRangesList.innerHTML = '';
      deleteRanges.forEach((r, idx) => {
        const li = document.createElement('li');
        const span = document.createElement('span');
        span.textContent = `${formatSeconds(r.start)} - ${formatSeconds(r.end)}`;
        const btn = document.createElement('button');
        btn.className = 'del-range-remove';
        btn.dataset.index = String(idx);
        btn.textContent = '\u00d7';
        btn.setAttribute('aria-label', t('btn.remove'));
        btn.addEventListener('click', () => {
          deleteRanges.splice(idx, 1);
          renderDeleteRanges();
          toast(t('msg.delete-ranges-removed'));
        });
        li.appendChild(span);
        li.appendChild(btn);
        delRangesList.appendChild(li);
      });
      updateDurationCounter();
    }

    if (document.getElementById('btn-add-delete-range')) {
      document.getElementById('btn-add-delete-range').addEventListener('click', async () => {
        if (!currentFile || String(currentFile).trim() === '') { toast(t('msg.no-video')); return; }
        const s = parseSeconds(delFromInput.value);
        const e = parseSeconds(delToInput.value);
        if (!duration || e <= s || e > duration) { toast(t('msg.invalid-range')); return; }
        deleteRanges.push({ start: s, end: e });
        deleteRanges.sort((a, b) => a.start - b.start);
        renderDeleteRanges();
        delFromInput.value = '';
        delToInput.value = '';
        toast(t('msg.delete-ranges-added'));
      });
    }

    if (delExportBtn) {
       delExportBtn.addEventListener('click', async () => {
         if (exportInProgress) return;
         console.log('[DeleteExport] currentFile=', currentFile, 'duration=', duration, 'ranges=', deleteRanges.length);
         if (!currentFile || String(currentFile).trim() === '') { toast(t('msg.no-video')); return; }
         if (!duration || duration <= 0) { toast(t('msg.invalid-duration')); return; }
         if (deleteRanges.length === 0) { toast(t('msg.no-delete-ranges')); return; }
         try {
           const path = await resolveExportDest();
           if (!path) return;
           const encoderPref = document.getElementById('export-encoder')?.value || 'copy';
           const qualityPreset = document.getElementById('export-preset')?.value || 'fast';
           setExportBusy(true);
           startExportPoll();
           const ranges = deleteRanges.map(r => [r.start, r.end]);
           await invoke('project_export_delete_ranges', {
             sourcePath: currentFile,
             duration: duration || 0,
             deleteRanges: ranges,
             outputPath: path,
             encoderPref: encoderPref,
             qualityPreset: qualityPreset,
           });
           const name = path.split('/').pop() || path.split('\\').pop();
           const encoder = await exportEncoderLabel();
           toast(t('msg.export-complete', { name }) + (encoder ? ' \u2022 ' + encoder : ''));
         } catch (e) {
           stopExportPoll();
           toast(t('msg.export-failed', { error: e }));
         } finally {
           stopExportPoll();
           setExportBusy(false);
         }
       });
    }

    // ---- Preview edit toggle (skip deleted ranges during playback) ----
    const btnPreviewEdit = document.getElementById('btn-preview-edit');
    if (btnPreviewEdit) {
      btnPreviewEdit.setAttribute('aria-pressed', 'false');
      btnPreviewEdit.addEventListener('click', () => {
        previewEdited = !previewEdited;
        btnPreviewEdit.classList.toggle('active', previewEdited);
        btnPreviewEdit.setAttribute('aria-pressed', String(previewEdited));
        toast(previewEdited ? t('msg.preview-edited') : t('msg.preview-original'));
      });
    }

    // ---- Preview around cut: play 3s before/after each cut boundary ----
    const btnAroundCut = document.getElementById('btn-preview-around-cut');
    if (btnAroundCut) {
      btnAroundCut.addEventListener('click', async () => {
        if (aroundCutRunning) { aroundCutCancel = true; invoke('player_clear_window').catch(e => { console.error("player_seek failed", e); }); return; }
        if (!currentFile || !duration) { toast(t('msg.no-video')); return; }
        // Merge overlapping delete ranges so preview reflects actual final cuts.
        const sortedRanges = [...deleteRanges].sort((a, b) => (a.start || 0) - (b.start || 0));
        const merged = [];
        for (const r of sortedRanges) {
          const s = r.start || 0;
          const e = r.end || 0;
          if (!isFinite(s) || !isFinite(e) || e <= s) continue;
          if (merged.length && s <= merged[merged.length - 1].end) {
            merged[merged.length - 1].end = Math.max(merged[merged.length - 1].end, e);
          } else {
            merged.push({ start: s, end: e });
          }
        }
        if (merged.length === 0) { toast(t('msg.no-cuts')); return; }
        // Kept intervals = complement of deleted ranges.
        const kept = [];
        let cursor = 0;
        for (const r of merged) {
          if (r.start > cursor) kept.push({ start: cursor, end: r.start });
          cursor = Math.max(cursor, r.end);
        }
        if (cursor < duration) kept.push({ start: cursor, end: duration });
        function leftKept(t) {
          let best = null;
          for (const k of kept) {
            if (k.end <= t + 1e-9 && k.start < t) {
              if (!best || k.end > best.end) best = k;
            }
          }
          return best;
        }
        function rightKept(t) {
          let best = null;
          for (const k of kept) {
            if (k.start >= t - 1e-9 && k.end > t) {
              if (!best || k.start < best.start) best = k;
            }
          }
          return best;
        }
        // Preview up to 3s of KEPT content on each side of a cut, never
        // crossing into deleted material.
        const segs = [];
        for (const r of merged) {
          const lk = leftKept(r.start);
          if (lk) {
            const s = Math.max(lk.start, r.start - 3);
            const e = r.start;
            if (e - s > 0.01) segs.push({ start: s, end: e });
          }
          const rk = rightKept(r.end);
          if (rk) {
            const s = r.end;
            const e = Math.min(rk.end, r.end + 3);
            if (e - s > 0.01) segs.push({ start: s, end: e });
          }
        }
        segs.sort((a, b) => a.start - b.start);
        const segments = [];
        for (const sg of segs) {
          const last = segments[segments.length - 1];
          if (last && Math.abs(last.start - sg.start) < 1e-9 && Math.abs(last.end - sg.end) < 1e-9) continue;
          segments.push(sg);
        }
        if (segments.length === 0) { toast(t('msg.no-cuts')); return; }
        aroundCutRunning = true;
        aroundCutCancel = false;
        btnAroundCut.classList.add('active');
        btnAroundCut.disabled = false;
        toast(t('msg.previewing-cuts'));
        try {
          if (!isPlaying) {
            await invoke('player_play_pause').catch(e => { console.error("player_play_pause failed", e); });
            isPlaying = true;
          }
          for (const seg of segments) {
            if (aroundCutCancel) break;
            const start = seg.start;
            const end = seg.end;
             seekTargetTime = start;
             acquireSeekLock(start);
             currentDisplayTime = start;
            try {
              const gen = await invoke('player_play_window', { start, end });
              await new Promise((resolve) => {
                let finished = false;
                const finish = () => { if (!finished) { finished = true; resolve(); } };
                const maxMs = Math.max(1000, Math.ceil(((end - start) + 2) * 1000));
                const to = setTimeout(finish, maxMs);
                const cancelCheck = setInterval(() => { if (aroundCutCancel) { clearTimeout(to); finish(); } }, 100);
                setTimeout(() => clearInterval(cancelCheck), maxMs + 50);
                (async () => {
                  try {
                    const { listen } = await import('@tauri-apps/api/event');
                    const unlisten = await listen('preview-window-ended', (e) => {
                      const p = e && e.payload;
                      const g = (p && typeof p === 'object') ? p.generation : p;
                      if (g === gen) { clearTimeout(to); finish(); }
                    });
                    setTimeout(() => { try { unlisten(); } catch (err) {} }, maxMs + 100);
                  } catch (err) { /* ignore */ }
                })();
              });
            } catch (e) {
              await seekPlayer(start);
            }
            if (aroundCutCancel) break;
          }
        } catch (e) {
          toast(t('msg.export-failed', { error: e }));
        } finally {
          if (isPlaying) {
            await invoke('player_play_pause').catch(e => { console.error("player_play_pause failed", e); });
            isPlaying = false;
          }
          aroundCutRunning = false;
          aroundCutCancel = false;
          btnAroundCut.classList.remove('active');
          await invoke('player_clear_window').catch(e => { console.error("player_seek failed", e); });
          await refreshState();
        }
      });
    }

    updateDurationCounter();

/* ============================================================
   MERGE PAGE FEATURE
   ============================================================ */
    let mergeClips = []; // [{path, name, duration}]
    const mergePage = document.getElementById('merge-page');
    const mergeList = document.getElementById('merge-list');
    const mergeEmpty = document.getElementById('merge-empty');

    function moveMergeClip(idx, direction) {
      const target = idx + direction;
      if (idx < 0 || idx >= mergeClips.length || target < 0 || target >= mergeClips.length) return;
      const [moved] = mergeClips.splice(idx, 1);
      mergeClips.splice(target, 0, moved);
      renderMergeList();
    }

    function renderMergeList() {
      if (!mergeList) return;
      mergeList.innerHTML = '';
      mergeClips.forEach((c, idx) => {
        const div = document.createElement('div');
        div.className = 'merge-item';
        div.setAttribute('draggable', 'true');
        div.dataset.mergeIndex = idx;
        div.innerHTML = `
          <div class="merge-index">${idx + 1}</div>
          <div class="merge-name" title="${escHtml(c.name)}"><bdi>${escHtml(c.name)}</bdi></div>
          <div class="merge-actions">
            <button class="merge-btn merge-move-up" data-index="${idx}" aria-label="${t('btn.moveUp')}" ${idx === 0 ? 'disabled' : ''}>↑</button>
            <button class="merge-btn merge-move-down" data-index="${idx}" aria-label="${t('btn.moveDown')}" ${idx === mergeClips.length - 1 ? 'disabled' : ''}>↓</button>
            <button class="merge-btn merge-remove" data-index="${idx}">${t('btn.remove')}</button>
          </div>
        `;
        applyI18n(div);
        div.querySelector('.merge-move-up')?.addEventListener('click', () => moveMergeClip(idx, -1));
        div.querySelector('.merge-move-down')?.addEventListener('click', () => moveMergeClip(idx, 1));
        div.querySelector('.merge-remove')?.addEventListener('click', () => {
          mergeClips.splice(idx, 1);
          renderMergeList();
        });
        // Drag & drop reorder
        div.addEventListener('dragstart', (e) => {
          e.dataTransfer.effectAllowed = 'move';
          e.dataTransfer.setData('text/plain', idx.toString());
          div.classList.add('is-dragging');
        });
        div.addEventListener('dragend', () => div.classList.remove('is-dragging'));
        div.addEventListener('dragover', (e) => { e.preventDefault(); div.classList.add('drag-over'); });
        div.addEventListener('dragleave', () => div.classList.remove('drag-over'));
        div.addEventListener('drop', (e) => {
          e.preventDefault();
          div.classList.remove('drag-over');
          const from = parseInt(e.dataTransfer.getData('text/plain'), 10);
          if (isNaN(from) || from === idx) return;
          const [moved] = mergeClips.splice(from, 1);
          mergeClips.splice(idx, 0, moved);
          renderMergeList();
        });
        mergeList.appendChild(div);
      });
      if (mergeEmpty) mergeEmpty.style.display = mergeClips.length === 0 ? 'block' : 'none';
    }

    document.getElementById('btn-show-merge').addEventListener('click', async () => {
      await invoke('player_set_fullscreen', { fullscreen: false });
      document.getElementById('app').style.display = 'none';
      mergePage.style.display = 'block';
      renderMergeList();
    });

    document.getElementById('btn-back-merge').addEventListener('click', async () => {
      mergePage.style.display = 'none';
      const app = document.getElementById('app');
      app.style.removeProperty('display');
      scheduleSync();
    });

    document.getElementById('btn-merge-add').addEventListener('click', async () => {
      const paths = await invoke('open_video_files_dialog');
      if (!paths || paths.length === 0) return;
      for (const path of paths) {
        const name = path.split('/').pop() || path.split('\\').pop();
        // Try to get duration via probe command if available, fallback 0
        let duration = 0;
        try {
          duration = await invoke('media_probe_duration', { path });
        } catch (e) { /* probe not available */ }
        if (duration > 0) {
          mergeClips.push({ path, name, duration });
        } else {
          toast(t('msg.duration-failed', { name }));
        }
      }
      renderMergeList();
      toast(t('msg.merge-added'));
    });

    document.getElementById('btn-merge-export').addEventListener('click', async () => {
      if (mergeClips.length < 2) { toast(t('msg.merge-empty')); return; }
      const path = await resolveExportDest();
      if (!path) return;
      const encoderPref = document.getElementById('export-encoder')?.value || 'x264';
      const qualityPreset = document.getElementById('export-preset')?.value || 'fast';
      const clips = mergeClips.map((c, i) => ({
        id: i + 1,
        path: c.path,
        segments: [{ start: 0, end: c.duration || 0 }],
      }));
      const edl = {
        version: 1,
        clips,
        tracks: [
          { kind: 'video', enabled: true, index: 0 },
          { kind: 'audio', enabled: true, index: 1 },
        ],
        export: { mode: (encoderPref === 'copy' ? 'stream-copy' : 'reencode'), preset: qualityPreset, container: 'mp4', destination: path },
      };
      try {
        setExportBusy(true);
        startExportPoll();
        await invoke('project_export', {
          edlJson: JSON.stringify(edl),
          outputPath: path,
          encoderPref: encoderPref,
          qualityPreset: qualityPreset,
        });
        stopExportPoll();
        toast(t('msg.merge-exported'));
        mergePage.style.display = 'none';
        const app = document.getElementById('app');
        app.style.removeProperty('display');
        scheduleSync();
      } catch (e) { toast(t('msg.merge-failed', { error: e })); }
      finally { stopExportPoll(); setExportBusy(false); }
    });

    /* ============================================================
       SPLIT VIDEO FEATURE
       ============================================================ */
    let splitSegments = [];
    function renderSplitList() {
      const list = document.getElementById('split-list');
      if (!list) return;
      list.innerHTML = '';
      splitSegments.forEach((sp, idx) => {
        const li = document.createElement('li');
        li.textContent = `${formatSeconds(sp.start)} - ${formatSeconds(sp.end)} -> ${sp.name}`;
        const btn = document.createElement('button');
        btn.textContent = '\u00d7';
        btn.addEventListener('click', () => { splitSegments.splice(idx, 1); renderSplitList(); });
        li.appendChild(btn);
        list.appendChild(li);
      });
    }
    document.getElementById('btn-add-split')?.addEventListener('click', () => {
      if (!currentFile) { toast(t('msg.no-video')); return; }
      const s = parseSeconds(document.getElementById('split-from').value);
      const e = parseSeconds(document.getElementById('split-to').value);
      const name = document.getElementById('split-name').value.trim();
      if (!duration || e <= s || e > duration) { toast(t('msg.invalid-range')); return; }
      if (!name) { toast(t('msg.enterOutputName')); return; }
      splitSegments.push({ start: s, end: e, name });
      renderSplitList();
    });
    document.getElementById('btn-split-export')?.addEventListener('click', async () => {
      if (!currentFile || splitSegments.length === 0) { toast(t('msg.no-delete-ranges')); return; }
      const dir = String(currentFile).replace(/\\/g, '/').replace(/[^\/]*$/, '');
      const segs = splitSegments.map(sp => ({ start: sp.start, end: sp.end, output_path: dir + sp.name }));
      setExportBusy(true);
      try {
        await invoke('split_video', { sourcePath: currentFile, segments: segs });
        toast(t('msg.splitExportComplete'));
      } catch (err) {
        toast(t('msg.export-failed', { error: err }));
      } finally {
        setExportBusy(false);
      }
    });

    init().catch((e) => console.error('init failed', e));
