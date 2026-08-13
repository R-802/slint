// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! Pass that lowers the synthetic `backdrop-blur` property to a BackdropBlur element.
//! Only supported on `Rectangle` elements, mirroring lower_shadows.rs.

use crate::diagnostics::BuildDiagnostics;
use crate::expression_tree::BindingExpression;
use crate::{expression_tree::Expression, object_tree::*};
use crate::{expression_tree::NamedReference, typeregister::TypeRegister};
use smol_str::{SmolStr, format_smolstr};
use std::cell::RefCell;
use std::rc::Rc;

const BACKDROP_BLUR: &str = "backdrop-blur";

// Creates a new BackdropBlur element holding the blur binding, sized to follow `sibling_element`'s
// geometry and clipped to its corner radii.
fn create_backdrop_blur_element(
    binding: BindingExpression,
    sibling_element: &ElementRc,
    type_register: &TypeRegister,
    diag: &mut BuildDiagnostics,
) -> Option<Element> {
    if matches!(sibling_element.borrow().builtin_type(), Some(b) if b.name != "Rectangle") {
        diag.push_error(
            format!(
                "The {BACKDROP_BLUR} property is only supported on Rectangle elements right now"
            ),
            &binding,
        );
        return None;
    }

    let mut element = Element {
        id: format_smolstr!("{}-backdrop-blur", sibling_element.borrow().id),
        base_type: type_register.lookup_builtin_element("BackdropBlur").unwrap(),
        enclosing_component: sibling_element.borrow().enclosing_component.clone(),
        bindings: crate::object_tree::BindingsMap::from_iter([(
            SmolStr::new_static("blur"),
            RefCell::new(binding),
        )])
        .into(),
        ..Default::default()
    };

    // Forward the corner radii so the blur is clipped to the same shape as the rectangle.
    for property_name in super::border_radius::BORDER_RADIUS_PROPERTIES {
        let source_property = if sibling_element.borrow().is_binding_set(property_name, true) {
            Some(SmolStr::new_static(property_name))
        } else if sibling_element.borrow().is_binding_set("border-radius", true) {
            Some(SmolStr::new_static("border-radius"))
        } else {
            None
        };

        if let Some(source_property) = source_property {
            element.set_binding(
                SmolStr::new_static(property_name),
                Expression::PropertyReference(NamedReference::new(
                    sibling_element,
                    source_property,
                ))
                .into(),
            );
        }
    }

    Some(element)
}

// For a repeated element with a backdrop blur, the blur becomes the new root so it renders below
// the repeated element - the same placement drop shadows use.
fn inject_backdrop_blur_in_repeated_element(
    binding: BindingExpression,
    repeated_element: &ElementRc,
    type_register: &TypeRegister,
    diag: &mut BuildDiagnostics,
) {
    let element_with_backdrop_property =
        &repeated_element.borrow().base_type.as_component().root_element.clone();

    let blur_element = match create_backdrop_blur_element(
        binding,
        element_with_backdrop_property,
        type_register,
        diag,
    ) {
        Some(element) => element,
        None => return,
    };

    crate::object_tree::inject_element_as_repeated_element(
        repeated_element,
        Element::make_rc(blur_element),
    );
}

fn take_backdrop_property_binding(element: &ElementRc) -> Option<BindingExpression> {
    let property_name = SmolStr::new_static(BACKDROP_BLUR);
    let mut element = element.borrow_mut();
    element.take_binding(&property_name).map(|binding| {
        // Remove the backdrop property that was also materialized as a fake property by now.
        element.property_declarations.remove(&property_name);
        binding
    })
}

pub fn lower_backdrop_blur_properties(
    component: &Rc<Component>,
    type_register: &TypeRegister,
    diag: &mut BuildDiagnostics,
) {
    if let Some(binding) = take_backdrop_property_binding(&component.root_element) {
        diag.push_warning(
            format!(
                "The {BACKDROP_BLUR} property cannot be used on the root element, there is nothing behind it to blur"
            ),
            &binding,
        );
    }

    recurse_elem_including_sub_components_no_borrow(component, &(), &mut |elem, _| {
        // Repeater handling: the blur becomes the new root, so it renders underneath.
        if elem.borrow().repeated.is_some() {
            // Take the binding up front and release every Rc clone before
            // `inject_element_as_repeated_element`, which asserts strong_count == 2.
            let binding = {
                let component = elem.borrow().base_type.as_component().clone();
                take_backdrop_property_binding(&component.root_element)
            };

            if let Some(binding) = binding {
                inject_backdrop_blur_in_repeated_element(binding, elem, type_register, diag);
            }
        }

        let old_children = {
            let mut elem = elem.borrow_mut();
            let new_children = Vec::with_capacity(elem.children.len());
            std::mem::replace(&mut elem.children, new_children)
        };

        // The blur element renders BEFORE the rectangle, so it blurs what is already composited
        // and the rectangle's own fill draws on top of it.
        for child in old_children {
            if let Some(binding) = take_backdrop_property_binding(&child)
                && let Some(mut blur_elem) =
                    create_backdrop_blur_element(binding, &child, type_register, diag)
            {
                blur_elem.geometry_props.clone_from(&child.borrow().geometry_props);
                elem.borrow_mut().children.push(ElementRc::new(blur_elem.into()));
            }

            elem.borrow_mut().children.push(child);
        }
    });
}
