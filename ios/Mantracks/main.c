// iOS entry point. The whole app is the Rust crate at the repository root (`src/lib.rs`), linked
// as a static library by the "Build Rust" phase; this hands control straight to it.

extern void mantracks_main(void);

int main(int argc, char *argv[]) {
    (void)argc;
    (void)argv;
    mantracks_main(); // runs UIApplicationMain via rune::run; never returns
    return 0;
}
