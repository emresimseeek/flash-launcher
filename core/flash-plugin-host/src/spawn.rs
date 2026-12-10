//! The OS side of [`Spawn`]: piped stdio, the process contained for its tree kill, the SIGPIPE
//! guard on the pipe Flash writes.

use std::io;
use std::process::{Child, Command, Stdio};

use crate::api::{BoxConfinement, Kill, Reap, Spawn, SpawnSpec, Spawned};
use crate::os::{self, KillTarget};

/// Starts real processes.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsSpawn;

struct OsKill(KillTarget);

impl Kill for OsKill {
    fn kill(&self) -> io::Result<()> {
        self.0.kill_tree()
    }
}

struct OsReap(Child);

impl Reap for OsReap {
    fn wait(&mut self) -> io::Result<()> {
        self.0.wait().map(|_| ())
    }

    fn wait_code(&mut self) -> io::Result<Option<i32>> {
        self.0.wait().map(|status| status.code())
    }
}

fn abandon(mut child: Child, target: Option<&KillTarget>) {
    match target {
        Some(target) => {
            let _ = target.kill_tree();
        }
        None => {
            let _ = child.kill();
        }
    }
    let _ = child.wait();
}

impl OsSpawn {
    fn spawn_contained(
        spec: &SpawnSpec,
        contain: impl FnOnce(&Child) -> io::Result<KillTarget>,
    ) -> io::Result<Spawned> {
        let mut command = Command::new(&spec.program);
        command
            .args(&spec.args)
            .current_dir(&spec.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        os::prepare(&mut command);
        let mut child = command.spawn()?;
        let target = match contain(&child) {
            Ok(target) => target,
            Err(e) => {
                abandon(child, None);
                return Err(e);
            }
        };
        let (Some(stdin), Some(stdout), Some(stderr)) =
            (child.stdin.take(), child.stdout.take(), child.stderr.take())
        else {
            abandon(child, Some(&target));
            return Err(io::Error::other("a pipe is missing"));
        };
        if let Err(e) = os::guard_sigpipe(&stdin) {
            abandon(child, Some(&target));
            return Err(e);
        }
        Ok(Spawned {
            stdin: Box::new(stdin),
            stdout: Box::new(stdout),
            stderr: Box::new(stderr),
            kill: Box::new(OsKill(target)),
            reap: Box::new(OsReap(child)),
        })
    }
}

impl Spawn for OsSpawn {
    fn spawn(&self, spec: &SpawnSpec) -> io::Result<Spawned> {
        Self::spawn_contained(spec, os::contain)
    }

    fn spawn_box(&self, spec: &SpawnSpec, confinement: BoxConfinement) -> io::Result<Spawned> {
        Self::spawn_contained(spec, |child| os::contain_box(child, confinement))
    }

    fn spawn_script(&self, spec: &SpawnSpec) -> io::Result<Spawned> {
        let mut command = Command::new(&spec.program);
        command
            .args(&spec.args)
            .current_dir(&spec.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        os::prepare(&mut command);
        let mut child = command.spawn()?;
        let target = match os::contain(&child) {
            Ok(target) => target,
            Err(e) => {
                abandon(child, None);
                return Err(e);
            }
        };
        let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            abandon(child, Some(&target));
            return Err(io::Error::other("a pipe is missing"));
        };
        Ok(Spawned {
            stdin: Box::new(io::sink()),
            stdout: Box::new(stdout),
            stderr: Box::new(stderr),
            kill: Box::new(OsKill(target)),
            reap: Box::new(OsReap(child)),
        })
    }
}
