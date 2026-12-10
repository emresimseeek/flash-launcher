import FlashCore

extension LauncherController {
    var pack16AEmptyMessage: String? {
        switch session.scope {
        case .folderBrowse: "No folders found yet"
        case .largeFiles: "No large files found"
        case .gitRepos: "No Git repositories found yet"
        case .sshHosts: "No hosts found in ~/.ssh/config"
        case .devTester: "Type a cron expression or /pattern/flags sample text"
        case .fileBuffer: "File Buffer is empty"
        case .batchRename: "Add files to File Buffer, then type a rename rule"
        case .docker: "No Docker containers found"
        case .pasteStack: "Paste stack is empty"
        case .hyperKey: "No Hyper Key bindings yet (type bind <key> <target>)"
        case .otp: "No 2FA accounts yet"
        case .imageTools: "No image selected"
        case .diskCacheHunter: "No dev cache folders found"
        case .fileHash: "Type a file path to compute SHA-256 and BLAKE3"
        case .folderRules: "No folder rules configured yet"
        case .lanDrop: "Type a file path to start a LAN Drop share"
        case .hostsProfiles: "No hosts entries or profiles found"
        case .envManager: "No matching environment variables or PATH entries"
        case .duplicateFinder: "No duplicate files found"
        case .desktopTidy: "Desktop is already tidy"
        case .startupServices: "No startup items found"
        case .archiveInspector: "Type a .zip or .tar path to inspect its contents"
        case .appLeftovers: "No application data folders found"
        case .certInspector: "Paste PEM certificate or type a .pem/.crt/.cer/.der path"
        case .folderTemplates: "Type '<template> <project-name>' to preview a folder scaffold"
        case .passwordAudit: "Type a password to audit offline in RAM (never saved)"
        case .dirCompare: "Type 'left_folder | right_folder' to compare with BLAKE3"
        case .gitignoreGen: "Type stack names (e.g. 'rust macos vscode') or 'check <path>'"
        case .markdownTools: "Paste CSV/TSV/pipe table, or prefix with toc: or links:"
        case .subnetCalc: "Type IPv4/IPv6 CIDR (e.g. 192.168.1.42/24) or '<ip> in <cidr>'"
        case .envDiff: "Paste .env --- .env.example or path1 | path2 (values redacted)"
        case .httpInspector: "Paste a curl command or https:// URL (offline, secrets redacted)"
        case .workspaces: "No workspaces yet (type new Focus | https://github.com)"
        default: nil
        }
    }

    func enterPack16AScopeNamed(_ name: String) -> Bool {
        switch name {
        case "folder_browse": enter(.folderBrowse)
        case "large_files": enter(.largeFiles)
        case "git_repos": enter(.gitRepos)
        case "ssh_hosts": enter(.sshHosts)
        case "dev_tester": enter(.devTester)
        case "file_buffer": enter(.fileBuffer)
        case "batch_rename": enter(.batchRename)
        case "docker": enter(.docker)
        case "paste_stack": enter(.pasteStack)
        case "hyper_key": enter(.hyperKey)
        case "shortcut_cheatsheet": enter(.shortcutCheatsheet)
        case "otp": enter(.otp)
        case "image_tools": enter(.imageTools)
        case "disk_cache": enter(.diskCacheHunter)
        case "file_hash": enter(.fileHash)
        case "folder_rules": enter(.folderRules)
        case "lan_drop": enter(.lanDrop)
        case "hosts_profiles": enter(.hostsProfiles)
        case "env_manager": enter(.envManager)
        case "duplicate_finder": enter(.duplicateFinder)
        case "desktop_tidy": enter(.desktopTidy)
        case "startup_services": enter(.startupServices)
        case "archive_inspector": enter(.archiveInspector)
        case "app_leftovers": enter(.appLeftovers)
        case "cert_inspector": enter(.certInspector)
        case "folder_templates": enter(.folderTemplates)
        case "password_audit": enter(.passwordAudit)
        case "dir_compare": enter(.dirCompare)
        case "gitignore_gen": enter(.gitignoreGen)
        case "markdown_tools": enter(.markdownTools)
        case "subnet_calc": enter(.subnetCalc)
        case "env_diff": enter(.envDiff)
        case "http_inspector": enter(.httpInspector)
        case "workspaces": enter(.workspaces)
        default: return false
        }
        return true
    }
}
