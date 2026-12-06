use std::path::PathBuf;

use fx_commands::CommandId;
use fx_core::{Batch, SortKey};
use fx_fs::recycle::Recycled;
use fx_fs::{Change, DirEvent, Outcome, SearchStats};

use crate::git::GitBranches;
use fx_preview::Preview;
use fx_store::{Layout, Settings, Tag, TagId};
use fx_win::fileop::OpEvent;
use fx_win::shellfolder::ShellChild;
use fx_win::sys::{Drive, KnownFolder};

use crate::history::Location;
use crate::state::{PaneId, RecentItem};
use crate::upgrade::Status;

/// Tout ce qui peut modifier l'état : entrées utilisateur et résultats des workers.
#[derive(Debug)]
pub enum Msg {
    /// Commande du registre (raccourci, barre d'outils, menu, palette).
    Command(CommandId),
    /// Démarrage : ouvre `start` s'il est fourni, sinon restaure `session`. Avec
    /// `start_in_new_tab` (dossier ouvert par une autre application), la session est
    /// restaurée quand même et `start` s'ouvre dans un nouvel onglet, affiché.
    Startup {
        start: Option<PathBuf>,
        session: Option<fx_store::Session>,
        start_in_new_tab: bool,
    },

    // --- Navigation et onglets ---
    Navigate(Location),
    NavigatePane(PaneId, Location),
    OpenInNewTab(Location),
    SelectTab(usize),
    CloseTab(usize),
    MoveTab {
        from: usize,
        to: usize,
    },
    /// Onglet lâché hors de la barre d'onglets : il part dans une nouvelle fenêtre placée en
    /// `rect` (pixels physiques). Sans effet s'il est le seul onglet.
    DetachTab {
        index: usize,
        rect: Option<[i32; 4]>,
    },
    /// Onglet parti dans une autre fenêtre folder : retiré sans être proposé à la
    /// réouverture.
    RemoveTab(usize),
    /// Onglet venu d'une autre fenêtre folder, inséré en `index` et activé : emplacement et
    /// historique de son volet (cf. `Location::window_arg`, `History::saved`).
    AdoptTab {
        path: PathBuf,
        back: Vec<PathBuf>,
        forward: Vec<PathBuf>,
        index: usize,
    },
    /// Rouvre l'onglet fermé `i` de `AppState::closed_tabs` (0 = le plus ancien) et le
    /// retire de la liste.
    ReopenClosedTab(usize),
    /// Retire ces dossiers de l'historique de navigation.
    ForgetVisits(Vec<PathBuf>),
    FocusPane(PaneId),
    /// L'onglet `i` quitte la barre : ses volets s'ajoutent à droite de ceux de l'onglet
    /// actif (multiview), avec leur contenu et leur historique.
    MergeTabIntoPane(usize),
    /// Ferme ce volet de l'onglet actif (multiview ; les autres restent).
    ClosePane(PaneId),
    /// Ouvre un fichier avec son application par défaut (ou navigue si c'est un dossier).
    OpenPath(PathBuf),
    /// Texte validé dans la barre d'adresse (variables d'environnement déjà développées) :
    /// chemin, absolu ou relatif au dossier courant, ou commande (`cmd`, `code .`).
    OpenAddress(String),
    /// Page des Paramètres de Windows (`ms-settings:…`, ex. `ms-settings:colors`).
    OpenSystemSettings(&'static str),
    /// Fenêtre Propriétés de folder pour un chemin.
    Properties(PathBuf),
    /// Fenêtre Propriétés de Windows (onglets avancés : sécurité, versions…).
    NativeProperties(PathBuf),
    /// Corbeille : restaure la sélection, ou tout (`all`).
    RestoreRecycled {
        all: bool,
    },
    /// Colle le presse-papiers dans un dossier précis.
    PasteInto(PathBuf),

    // --- Liste (positions d'affichage, après filtre) ---
    Click {
        pane: PaneId,
        pos: usize,
        ctrl: bool,
        shift: bool,
    },
    /// Double-clic ou Entrée.
    Activate {
        pane: PaneId,
        pos: usize,
    },
    /// Sélection rectangulaire ou saisie au clavier : remplace (ou étend) la sélection.
    SelectPositions {
        pane: PaneId,
        positions: Vec<usize>,
        extend: bool,
    },
    /// Clic dans une colonne de la vue Colonnes (`column` 0 = la liste principale).
    ColumnClick {
        pane: PaneId,
        column: usize,
        pos: usize,
    },
    SetFilter {
        pane: PaneId,
        text: String,
    },
    Search {
        pane: PaneId,
        query: String,
    },
    SetLayout(Layout),
    SortBy(SortKey),
    SetGridSize(u16),

    // --- Édition ---
    BeginRename,
    CommitRename {
        pane: PaneId,
        id: u32,
        name: String,
    },
    CancelRename,
    /// Dépôt de fichiers dans `dest` ; `copy` : `Some(true)` copier, `Some(false)` déplacer,
    /// `None` : comme l'Explorateur (déplacer sur le même volume, copier sinon).
    DropPaths {
        dest: PathBuf,
        paths: Vec<PathBuf>,
        copy: Option<bool>,
    },
    /// Fichiers déposés sur la Corbeille : envoyés à la corbeille (après confirmation si
    /// elle est demandée dans les réglages).
    DropToRecycleBin(Vec<PathBuf>),
    ConfirmDialog,
    CancelDialog,
    ShowAbout,
    BulkRenameApply(Vec<(PathBuf, String)>),
    CancelOp(u64),
    /// Retire une opération terminée de l'historique du centre d'état.
    DismissOp(u64),
    DismissToast(u64),
    /// Exécute une commande de menu shell déjà invoquée (signalement : actualiser…).
    ShellInvoked {
        verb: Option<String>,
    },

    // --- Réglages et données ---
    UpdateSettings(Box<Settings>),
    SetTag {
        paths: Vec<PathBuf>,
        tag: TagId,
        on: bool,
    },
    SaveTag(Tag),
    DeleteTag(TagId),
    Pin(PathBuf),
    Unpin(PathBuf),
    MovePin {
        from: usize,
        to: usize,
    },
    TogglePalette,
    CloseOverlays,
    /// Le centre d'état ouvert par une opération a servi (survol) : il reste ouvert.
    KeepStatusCenter,
    /// L'UI a traité les demandes ponctuelles (`AppState::requests`).
    ConsumeRequests,

    // --- Résultats des workers ---
    ListingBatch {
        pane: PaneId,
        generation: u64,
        batch: Batch,
    },
    ListingFinished {
        pane: PaneId,
        generation: u64,
        result: Result<Outcome, String>,
    },
    ColumnBatch {
        pane: PaneId,
        generation: u64,
        batch: Batch,
    },
    ColumnFinished {
        pane: PaneId,
        generation: u64,
    },
    DirChanged(DirEvent),
    /// État relu d'éléments de `dir` après une opération (cf. [`crate::Effect::Restat`]).
    PathsChanged {
        dir: PathBuf,
        changes: Vec<Change>,
    },
    SearchFinished {
        pane: PaneId,
        generation: u64,
        stats: Option<SearchStats>,
    },
    OpEvent {
        op: u64,
        event: OpEvent,
    },
    OpFinished {
        op: u64,
        result: Result<bool, String>,
    },
    ClipboardState(bool),
    ClipboardFiles {
        dest: PathBuf,
        files: Vec<PathBuf>,
        cut: bool,
    },
    /// Lecteurs relus ; `seq` : ordre de la demande (cf. `AppState::drives_seq`).
    DrivesLoaded {
        seq: u64,
        drives: Vec<Drive>,
    },
    /// Volume monté ou retiré (clé USB, disque externe, partition) : relecture des lecteurs.
    VolumesChanged,
    KnownLoaded(Vec<(KnownFolder, PathBuf)>),
    RecentLoaded(Vec<RecentItem>),
    /// Historique des opérations lu dans la base (du plus récent au plus ancien).
    OpHistoryLoaded(Vec<fx_store::OpEntry>),
    /// Historique de navigation lu dans la base (du plus récent au plus ancien).
    VisitsLoaded(Vec<fx_store::Visit>),
    /// Onglets récemment fermés lus dans la base (du plus ancien au plus récent).
    ClosedTabsLoaded(Vec<PathBuf>),
    PreviewLoaded(Option<Preview>),
    GitBranch {
        pane: PaneId,
        dir: PathBuf,
        branch: Option<String>,
    },
    GitBranchesLoaded {
        pane: PaneId,
        dir: PathBuf,
        result: Result<GitBranches, String>,
    },
    /// Choix d'une branche dans le menu Git (nom passé à `git switch`).
    SwitchGitBranch(String),
    GitSwitched {
        pane: PaneId,
        dir: PathBuf,
        branch: String,
        result: Result<(), String>,
    },
    TagSaved(Tag),
    /// Chemins étiquetés supprimés (sur un lecteur présent) : leurs étiquettes sont oubliées.
    TaggedMissing(Vec<PathBuf>),
    RecycleBinLoaded {
        pane: PaneId,
        generation: u64,
        items: Vec<Recycled>,
    },
    /// La corbeille a changé hors des opérations suivies (vidée) : recharger.
    RecycleBinChanged,
    /// Éléments du réseau trouvés (au fil de la découverte) ; `done` : découverte terminée.
    NetworkLoaded {
        pane: PaneId,
        generation: u64,
        result: Result<Vec<ShellChild>, String>,
        done: bool,
    },
    WslLoaded(Vec<String>),
    /// Ouvre ou referme `path` dans l'arborescence de la barre latérale : racine `root` de
    /// `section`, ou l'un de ses sous-dossiers.
    ToggleTree {
        section: crate::tree::TreeSection,
        root: PathBuf,
        path: PathBuf,
    },
    SubdirsLoaded {
        generation: u64,
        result: Result<crate::tree::SubDirs, String>,
    },

    // --- Analyse de l'espace (cf. `disk`) ---
    /// Analyse `path` dans le volet actif (une analyse déjà ouverte qui le contient est
    /// reprise).
    AnalyzeSpace(PathBuf),
    /// Lecteurs choisis dans le menu d'analyse : le premier dans le volet actif, les
    /// suivants chacun dans un nouvel onglet.
    AnalyzeDrives(Vec<PathBuf>),
    DiskTab {
        pane: PaneId,
        tab: crate::disk::DiskTab,
    },
    /// Relance l'analyse de `root` (relecture complète).
    DiskRescan(PathBuf),
    DiskCancel(PathBuf),
    /// Quitte l'analyse : le volet revient au dossier regardé.
    CloseDiskUsage(PaneId),
    /// Nettoyage de la suggestion `index` de l'analyse de `root` (après confirmation).
    DiskClean {
        root: PathBuf,
        index: usize,
    },
    /// Taille des dossiers sélectionnés (`Effect::MeasureDirs`) ; `done` : total final.
    DirsMeasured {
        serial: u64,
        bytes: u64,
        done: bool,
    },
    DiskProgress {
        scan: u64,
        progress: fx_fs::diskscan::ScanProgress,
    },
    /// Fin d'une analyse ; `None` : annulée.
    DiskScanned {
        scan: u64,
        result: Option<Box<(fx_core::DiskTree, Vec<fx_fs::cleanup::Suggestion>)>>,
    },
    DiskRefreshed {
        scan: u64,
        dir: PathBuf,
        result: Option<Box<fx_fs::diskscan::Refreshed>>,
    },
    /// Contenu des dossiers à nettoyer, listé : confirmation demandée.
    CleanListed {
        title: &'static str,
        items: Vec<PathBuf>,
        bytes: u64,
        permanent: bool,
    },

    // --- Mise à jour (cf. `upgrade`) ---
    /// Recherche une nouvelle version ; `force` (demande explicite) ignore le résultat du
    /// jour et annonce le résultat, quel qu'il soit.
    CheckUpdate {
        force: bool,
    },
    /// Résultat ; `fresh` : vérifié en ligne (sinon lu dans le fichier partagé).
    UpdateChecked {
        status: Status,
        fresh: bool,
        force: bool,
    },
    /// Installe la mise à jour prête (l'installeur ferme puis relance folder).
    InstallUpdate,
    /// L'installeur est lancé : la fenêtre se ferme en enregistrant sa session.
    UpdateLaunched,

    Error(String),
}
