// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

use i_slint_compiler::diagnostics::BuildDiagnostics;
use i_slint_compiler::generator::OutputFormat;
use i_slint_compiler::object_tree::{ElementRc, recurse_elem};
use i_slint_compiler::parser::parse;
use i_slint_compiler::{CompilerConfiguration, compile_syntax_node};
use smol_str::ToSmolStr;

fn compile(source: &str) -> i_slint_compiler::object_tree::Document {
    let mut diagnostics = BuildDiagnostics::default();
    let syntax_node = parse(source.into(), None, &mut diagnostics);
    let compiler_config = CompilerConfiguration::new(OutputFormat::Interpreter);
    let (doc, diagnostics, _) =
        spin_on::spin_on(compile_syntax_node(syntax_node, diagnostics, compiler_config));
    assert!(!diagnostics.has_errors(), "{:?}", diagnostics.to_string_vec());
    doc
}

fn compile_diagnostics(source: &str) -> Vec<String> {
    let mut diagnostics = BuildDiagnostics::default();
    let syntax_node = parse(source.into(), None, &mut diagnostics);
    let compiler_config = CompilerConfiguration::new(OutputFormat::Interpreter);
    let (_, diagnostics, _) =
        spin_on::spin_on(compile_syntax_node(syntax_node, diagnostics, compiler_config));
    diagnostics.to_string_vec()
}

fn find_backdrop_blur(root: &ElementRc) -> ElementRc {
    let mut result = None;
    recurse_elem(root, &(), &mut |element, _| {
        if element.borrow().base_type.to_smolstr() == "BackdropBlur" {
            result = Some(element.clone());
        }
    });
    result.expect("BackdropBlur element should be generated")
}

fn root_of(doc: &i_slint_compiler::object_tree::Document) -> ElementRc {
    doc.exports.iter().next().unwrap().1.as_ref().left().unwrap().root_element.clone()
}

#[test]
fn backdrop_blur_lowers_to_element_before_the_rectangle() {
    let doc = compile(
        r#"
export component TestCase inherits Window {
    width: 200px;
    height: 200px;
    Rectangle {
        width: 100px;
        height: 80px;
        backdrop-blur: 24px;
        background: #ffffff20;
    }
}
"#,
    );

    let root = root_of(&doc);
    // The blur element is inserted as the sibling right before the rectangle it belongs to.
    let children = root.borrow().children.clone();
    let blur_index = children
        .iter()
        .position(|c| c.borrow().base_type.to_smolstr() == "BackdropBlur")
        .expect("BackdropBlur element should be generated");
    assert!(blur_index + 1 < children.len());
    assert_eq!(children[blur_index + 1].borrow().base_type.to_smolstr(), "Rectangle");

    let blur = find_backdrop_blur(&root);
    assert!(blur.borrow().binding("blur").is_some(), "blur binding missing");
    // The synthetic property must not survive on the rectangle itself.
    assert!(children[blur_index + 1].borrow().binding("backdrop-blur").is_none());
}

#[test]
fn backdrop_blur_forwards_border_radius() {
    let doc = compile(
        r#"
export component TestCase inherits Window {
    width: 200px;
    height: 200px;
    Rectangle {
        width: 100px;
        height: 80px;
        border-radius: 16px;
        backdrop-blur: 24px;
    }
}
"#,
    );

    let blur = find_backdrop_blur(&root_of(&doc));
    let blur_ref = blur.borrow();
    for property_name in [
        "border-top-left-radius",
        "border-top-right-radius",
        "border-bottom-right-radius",
        "border-bottom-left-radius",
    ] {
        assert!(blur_ref.binding(property_name).is_some(), "{property_name} binding missing");
    }
}

#[test]
fn backdrop_blur_forwards_per_corner_border_radius() {
    let doc = compile(
        r#"
export component TestCase inherits Window {
    width: 200px;
    height: 200px;
    Rectangle {
        width: 100px;
        height: 80px;
        border-top-left-radius: 4px;
        border-top-right-radius: 8px;
        border-bottom-right-radius: 12px;
        border-bottom-left-radius: 16px;
        backdrop-blur: 24px;
    }
}
"#,
    );

    let blur = find_backdrop_blur(&root_of(&doc));
    let blur_ref = blur.borrow();
    for property_name in [
        "border-top-left-radius",
        "border-top-right-radius",
        "border-bottom-right-radius",
        "border-bottom-left-radius",
    ] {
        assert!(blur_ref.binding(property_name).is_some(), "{property_name} binding missing");
    }
}

#[test]
fn backdrop_blur_on_non_rectangle_is_an_error() {
    let diags = compile_diagnostics(
        r#"
export component TestCase inherits Window {
    width: 200px;
    height: 200px;
    TouchArea {
        width: 100px;
        height: 80px;
        backdrop-blur: 24px;
    }
}
"#,
    );

    assert!(
        diags
            .iter()
            .any(|d| d.contains("backdrop-blur")
                && d.contains("only supported on Rectangle elements")),
        "expected a diagnostic about Rectangle, got {diags:?}"
    );
}

#[test]
fn backdrop_blur_on_root_warns() {
    // On the root element there is nothing composited behind the item to blur, so the pass takes
    // the binding and warns instead of generating an element.
    let diags = compile_diagnostics(
        r#"
export component TestCase inherits Window {
    width: 200px;
    height: 200px;
    backdrop-blur: 24px;
}
"#,
    );

    assert!(
        diags.iter().any(|d| d.contains("backdrop-blur") && d.contains("root element")),
        "expected a warning about the root element, got {diags:?}"
    );
}
