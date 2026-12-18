# screenfreeze build. Run `make help` for the targets.
#
# Signing uses the "Developer ID Application" certificate of TEAM_ID from your keychain.
# Notarization uses a notarytool keychain profile; create it once with `make notary-setup`.

APP_NAME       := screenfreeze
VERSION        := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
TEAM_ID        ?= T54RNM25LK
IDENTITY       ?= $(shell security find-identity -v -p codesigning | grep -m1 "Developer ID Application.*($(TEAM_ID))" | sed -E 's/.*"(.*)"/\1/')
NOTARY_PROFILE ?= screenfreeze-notary
TAP_REPO       ?= janhoy/homebrew-tap
TARGETS        := aarch64-apple-darwin x86_64-apple-darwin
# The universal build needs rustup, which provides the Intel target too.
# Point at rustup's binaries directly: a Homebrew rust earlier in PATH has no Intel target.
CARGO          ?= $(shell command -v rustup >/dev/null 2>&1 && echo "RUSTC=$$(rustup which rustc) $$(rustup which cargo)" || echo cargo)

DIST := dist
APP  := $(DIST)/$(APP_NAME).app
DMG  := $(DIST)/$(APP_NAME)-$(VERSION).dmg

.PHONY: help build test run preview app dmg notarize release tap notary-setup icon assets clean

help: ## Show the targets
	@grep -E '^[a-z-]+:.*## ' $(MAKEFILE_LIST) | awk -F':.*## ' '{printf "  %-14s %s\n", $$1, $$2}'

build: ## Debug build for this Mac
	$(CARGO) build

test: ## Run the tests
	$(CARGO) test

app: ## Signed universal (Apple silicon + Intel) app bundle in dist/
	@test -n "$(IDENTITY)" || { echo "No Developer ID Application certificate for team $(TEAM_ID) in the keychain"; exit 1; }
	for t in $(TARGETS); do rustup target add $$t >/dev/null 2>&1 || true; $(CARGO) build --release --target $$t || exit 1; done
	rm -rf "$(APP)"
	mkdir -p "$(APP)/Contents/MacOS"
	lipo -create $(foreach t,$(TARGETS),target/$(t)/release/$(APP_NAME)) -output "$(APP)/Contents/MacOS/$(APP_NAME)"
	sed 's/@VERSION@/$(VERSION)/g' packaging/Info.plist > "$(APP)/Contents/Info.plist"
	mkdir -p "$(APP)/Contents/Resources"
	cp packaging/AppIcon.icns "$(APP)/Contents/Resources/"
	codesign --force --options runtime --timestamp --sign "$(IDENTITY)" "$(APP)"
	codesign --verify --strict --verbose=1 "$(APP)"
	@echo "Built $(APP) $(VERSION), signed by $(IDENTITY)"

run: app ## Build the app and start it
	-pkill -f "$(APP_NAME).app/Contents/MacOS" ; sleep 1
	open "$(APP)"

dmg: app ## Signed disk image in dist/
	rm -rf "$(DIST)/dmg" "$(DMG)"
	mkdir -p "$(DIST)/dmg"
	cp -R "$(APP)" "$(DIST)/dmg/"
	ln -s /Applications "$(DIST)/dmg/Applications"
	hdiutil create -volname "$(APP_NAME) $(VERSION)" -srcfolder "$(DIST)/dmg" -ov -format UDZO "$(DMG)"
	rm -rf "$(DIST)/dmg"
	codesign --force --timestamp --sign "$(IDENTITY)" "$(DMG)"
	@echo "Built $(DMG)"

notarize: dmg ## Notarize and staple the disk image (needs `make notary-setup` once)
	xcrun notarytool submit "$(DMG)" --keychain-profile $(NOTARY_PROFILE) --wait
	xcrun stapler staple "$(DMG)"
	spctl --assess --type open --context context:primary-signature --verbose "$(DMG)"

release: ## Notarize, then publish the disk image as GitHub release v$(VERSION)
	@git diff --quiet HEAD || { echo "Commit your changes first"; exit 1; }
	$(MAKE) notarize
	git push
	gh release create v$(VERSION) "$(DMG)" --title "$(APP_NAME) $(VERSION)" --generate-notes --target $$(git rev-parse HEAD)

tap: ## Point the Homebrew cask in $(TAP_REPO) at release v$(VERSION), and push it
	@test -f "$(DMG)" || { echo "No $(DMG): run make release first"; exit 1; }
	@gh release view v$(VERSION) >/dev/null || { echo "No GitHub release v$(VERSION): run make release first"; exit 1; }
	tap=$$(mktemp -d) && \
	gh repo clone $(TAP_REPO) "$$tap" && \
	mkdir -p "$$tap/Casks" && \
	sed -e 's/@VERSION@/$(VERSION)/' -e "s/@SHA256@/$$(shasum -a 256 "$(DMG)" | cut -d' ' -f1)/" \
	  packaging/screenfreeze.rb.in > "$$tap/Casks/screenfreeze.rb" && \
	cd "$$tap" && git add Casks/screenfreeze.rb && \
	{ git diff --cached --quiet || { git commit -m "screenfreeze $(VERSION)" && git push; }; }
	@echo "Install with: brew install --cask $(subst homebrew-,,$(TAP_REPO))/screenfreeze"

notary-setup: ## Store notarization credentials in the keychain (asks for an app-specific password)
	@test -n "$(APPLE_ID)" || { echo "Usage: make notary-setup APPLE_ID=you@example.com"; exit 1; }
	xcrun notarytool store-credentials $(NOTARY_PROFILE) --apple-id "$(APPLE_ID)" --team-id $(TEAM_ID)

icon: ## Rebuild packaging/AppIcon.icns from packaging/icon.svg (needs rsvg-convert)
	mkdir -p "$(DIST)/AppIcon.iconset"
	for s in 16 32 128 256 512; do \
	  rsvg-convert -w $$s -h $$s packaging/icon.svg -o "$(DIST)/AppIcon.iconset/icon_$${s}x$${s}.png"; \
	  rsvg-convert -w $$((s*2)) -h $$((s*2)) packaging/icon.svg -o "$(DIST)/AppIcon.iconset/icon_$${s}x$${s}@2x.png"; \
	done
	iconutil -c icns "$(DIST)/AppIcon.iconset" -o packaging/AppIcon.icns

assets: ## Rebuild the PNGs in assets/ from their SVGs (needs rsvg-convert)
	rsvg-convert -w 1400 -h 400 assets/flashlight.svg -o assets/flashlight.png
	rsvg-convert -w 700 -h 420 assets/cat.svg -o assets/cat.png

preview: build ## Render frost frames into dist/ to check the look without a second display
	mkdir -p "$(DIST)"
	./target/debug/$(APP_NAME) --render-frost "$(DIST)"

clean: ## Remove build output
	$(CARGO) clean
	rm -rf "$(DIST)"
