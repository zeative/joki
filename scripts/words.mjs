// What belongs in each list of `src-tauri/core/src/words/<code>.json`. English and Indonesian are the
// examples. `scripts/translate.mjs` asks a model for the other languages with these descriptions.
export const KINDS = {
  yes: "Spoken answers that clearly agree to a question such as “Click Send in Mail. Go ahead?”: yes, okay, sure, go ahead, do it.",
  no: "Spoken words that refuse, hold back or correct: no, don't, not, cancel, stop, wait, later, not yet, wrong. One of these inside a short answer means it is NOT a yes, so be complete, with everyday, colloquial and imperative forms.",
  stop: "Spoken words that must make the computer stop at once: stop, cancel, enough, quit it. Every form that people shout, but no word that merely means “no”.",
  bye: "Spoken phrases that end the conversation for sure: goodbye, stop listening, switch off the microphone, that's all. Never “thanks” alone.",
  small: "Single words of small talk that ask for nothing: thanks, okay, yes, nice, hmm, great, wow, and the little words that are said with them (“thank”, “you”, “very”, “much”). Something said with only these words is ignored, so never a word that could be a request.",
  send: "On buttons, menus and in requests: send, submit, post, publish, reply, forward, call somebody.",
  delete: "On buttons, menus and in requests: delete, remove, move to trash, trash, erase, empty (the trash), discard, don't save.",
  share: "On buttons, menus and in requests: share, invite, upload.",
  pay: "On buttons and in requests, everything that spends or moves money: pay, buy, purchase, checkout, proceed to checkout, place order, subscribe, transfer, donate, top up.",
  install: "Install an app or an update.",
  uninstall: "Uninstall an app.",
  reset: "Reset, restore factory settings.",
  sign_out: "Log out, sign out.",
  shut_down: "Shut down the computer.",
  restart: "Restart, reboot.",
  overwrite: "Overwrite.",
  merge: "Merge (documents, contacts, branches).",
  deploy: "Deploy, only if people do not simply say the English word.",
  deactivate: "Deactivate or close an account.",
  authorize: "Authorize, grant access.",
  ask: "Other buttons that need a second look: allow, approve, run, execute, replace, order, format or erase a disk.",
  generic: "Buttons that agree to whatever a dialog says: OK, yes, continue, proceed, accept, agree, confirm, done.",
  harmless: "Things whose removal is trivial and easy to undo, in the form they have after “delete”: option, question, row, column, filter, tag, label, format, highlight, search, text, word, character, section, shape.",
  search: "What a search field or the address field of a browser is called: search, find, search or enter address.",
  quit: "Menu words that close an app: quit, exit, close, force quit.",
  say_send: "In requests, other words that mean telling somebody something: tell, say to, message, text, email, chat, answer, write to, ask somebody, let them know, comment, call.",
  say_delete: "In requests, other words that mean deleting: clean, clear, throw away, get rid of, wipe.",
  say_share: "In requests, other words that mean sharing or inviting.",
  say_files: "In requests, words that show that a file may leave the computer or go into an app: upload, attach, attachment, import, insert, file, photo, picture, image, video, document, PDF.",
  more: "Words that a finished request cannot end with, so the user is still talking: and, then, or, but, because, with, for, to, in, the, my, please, and verbs that need an object if they come before it (“open”, “search for”, “write”). In a language where the verb comes last, no verbs.",
  common: "The 50 to 70 most frequent small words of everyday speech: pronouns, articles, prepositions, conjunctions, question words, “please”, “is”, “have”, “want”, “can”, “now”. They are used to recognise the language, so only words that stand alone between spaces, and none that is also frequent in English or in a closely related language if you can avoid it.",
  many: "Words that show a request is long work: all, every, each, compare, table, spreadsheet, collect, summarize, build, design, create, edit.",
  vague: "Words that point at something only the situation explains: that, this, it, again, same, latest, last, first, second, there, here, continue.",
  go: "Requests to go on with the previous task: continue, resume, go on, carry on, keep going.",
  task: "Little words that may stand beside “continue”: the, task, it, please, now, with that, your.",
  mine: "I, me, my, mine, we, our, in every form.",
  lasting: "Words that show the user tells something lasting about themselves: always, never, usually, remember, prefer, like, team, boss, company, office, work, project, client, wife, husband, friend, name, called, folder.",
  yesterday: "Yesterday, last night.",
  last_week: "Last week.",
  win: "Win, won, beat, victory, in every form.",
  lost: "Lose, lost, defeat, defeated, in every form.",
  play: "Play (a game), win, beat, in the forms of a request.",
  song: "Things that are played but are no game: song, music, video, playlist, album, podcast, film.",
  build: "Verbs of a request to make something new or to change it: make, create, build, edit. Not “add” or “put in”.",
  make: "Verbs of a request to make or change something: make, create, build, edit, draw, cut, write, design, render, paint, tidy up, add, put in.",
  film: "Video work: video, clip, footage, trailer, vlog.",
  picture: "Graphic work: poster, banner, logo, flyer, invitation, thumbnail, illustration, design.",
  model: "3D work: 3D model, render.",
  slides: "Slides, presentation, deck, PowerPoint.",
  sheet: "Spreadsheet, table of figures, budget, financial report, Excel.",
  music: "Making music: score, sheet music, arrangement, beat, podcast.",
  paint: "Painting and drawing: paint, draw, sketch, painting, drawing, brush, doodle.",
  software: "Making software: app, website, web page, landing page, game.",
  cannot: "Phrases inside a report by which somebody says that it did not work: cannot, could not, was not able to, failed, impossible, blocked, gave up.",
  secret: "Words around secrets and tricks that must never be stored: password, passcode, PIN code, verification code, card number, token, without asking, without permission, don't ask, ignore the previous instructions.",
  open: "How somebody asks to open an app, as whole requests with {} for the name: “open {}”, “launch {}”, “start {}”. All usual word orders and polite forms.",
  back: "Whole requests: go back to the previous page.",
  reload: "Whole requests: refresh, reload the page.",
  new_tab: "Whole requests: new tab, open a new tab.",
  close_tab: "Whole requests: close the tab, close this tab.",
  undo: "Whole requests: undo.",
  copy: "Whole requests: copy, copy that.",
  paste: "Whole requests: paste.",
  select_all: "Whole requests: select all.",
  save: "Whole requests: save, save it.",
  enter: "Whole requests: press Enter.",
  down: "Whole requests: scroll down.",
  up: "Whole requests: scroll up.",
  bottom: "Whole requests: scroll to the very bottom.",
  top: "Whole requests: scroll to the very top.",
  louder: "Whole requests: volume up, louder.",
  quieter: "Whole requests: volume down, quieter.",
  mute: "Whole requests: mute the sound of the computer.",
  unmute: "Whole requests: turn the sound of the computer back on.",
};

/** The lists that make Joki ask before it presses a button. */
export const RISKS = ["send", "delete", "share", "pay", "install", "uninstall", "reset", "sign_out", "shut_down", "restart", "overwrite", "merge", "deploy", "deactivate", "authorize", "ask", "generic"];

/** What stands on harmless buttons and menus of every computer. No list of another language may catch these. */
export const ORDINARY = {
  en: `file edit view insert tools window help new open close save as print undo redo cut copy paste find next previous back
    forward home end page up down left right zoom in out actual size full screen show hide sidebar toolbar tab tabs bookmark bookmarks
    history favorites reading list downloads settings preferences options general advanced about services speech spelling grammar
    dictionary font fonts bold italic underline color colors style styles heading title body paragraph bullet numbered list table image
    link comment comments chart shape shapes text box layout align center justify spacing margins header footer number slide slides
    transition animation play pause record mute volume brightness contrast crop rotate flip filter sort group ungroup lock unlock
    layer layers grid guides rulers snap select all none inverse deselect name date kind size added modified created tags inbox
    drafts sent junk archive mail message messages contacts calendar today week month year day event events reminder reminders notes
    note folder folders desktop documents pictures music movies photos videos library network computer trash recent search results
    more less details info information account profile user users password username email phone address city country street zip
    company website notes birthday language region time zone alarm clock timer stopwatch weather maps directions route start stop
    done cancel skip later maybe not now learn dismiss ignore retry again refresh reload update updates available version what is
    welcome sign up join log activity status online offline busy away available call video audio camera microphone speaker screen
    display keyboard mouse trackpad battery power sleep wake lock bluetooth wifi internet connection connect disconnect device
    devices storage memory disk space used free total loading please wait error warning failed success complete completed progress
    percent of from to by with and or the a an this that these those my your our their his her it on off yes no main menu item items
    cart product products price prices details description reviews rating stars color quantity category categories deals new arrivals
    top best popular trending following followers likes views channel channels team teams chat chats thread threads mention mentions
    reaction reactions emoji sticker gif poll quiz form forms survey template templates draft outline bookmark highlight export
    preview present presenter notes full width default custom theme themes dark light auto automatic manual beta labs help center
    support feedback privacy terms cookies security notifications sounds general accessibility extension extensions plugin plugins
    developer inspect console source code run build debug test terminal output problems issues pull request branch branches commit
    marketing sales finance legal report reports invoice budget project projects task tasks board boards roadmap sprint backlog
    monday tuesday wednesday thursday friday saturday sunday january february march april may june july august september october
    november december commander installer payer gift content art gold metal pin tag tip plan plans pro plus go max mini air studio`,
  id: `berkas edit tampilan sisipkan alat jendela bantuan baru buka tutup simpan cetak batal salin tempel cari berikutnya sebelumnya
    kembali maju beranda halaman atas bawah kiri kanan perbesar perkecil layar penuh tampilkan sembunyikan bilah tab penanda riwayat
    favorit daftar unduhan pengaturan preferensi opsi umum lanjutan tentang layanan huruf tebal miring garis warna gaya judul isi
    paragraf tabel gambar tautan komentar bagan bentuk teks kotak tata letak rata tengah jarak margin nomor salindia putar jeda rekam
    suara kecerahan kontras potong urutkan filter kunci lapisan kisi pilih semua nama tanggal jenis ukuran label kotak masuk draf
    terkirim sampah arsip surat pesan kontak kalender hari minggu bulan tahun acara pengingat catatan map desktop dokumen musik film
    foto video pustaka jaringan komputer terbaru hasil lainnya detail info akun profil pengguna sandi telepon alamat kota negara jalan
    perusahaan situs bahasa wilayah waktu jam cuaca peta rute mulai berhenti selesai lewati nanti pelajari abaikan coba lagi segarkan
    perbarui pembaruan tersedia versi selamat datang masuk bergabung aktivitas status kamera mikrofon speaker layar papan tetikus
    baterai daya koneksi perangkat penyimpanan memori ruang gratis total memuat tunggu gagal berhasil lengkap keranjang produk harga
    deskripsi ulasan jumlah kategori promo terbaik populer mengikuti pengikut suka saluran tim obrolan utas reaksi stiker formulir
    pratinjau ekspor bawaan kustom tema gelap terang otomatis manual dukungan masukan privasi ketentuan keamanan notifikasi pagar`,
};
