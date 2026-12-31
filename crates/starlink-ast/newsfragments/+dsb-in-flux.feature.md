A `FluxFrame` or `SpecFluxFrame` can now hold a `DSBSpecFrame` as its spectral Frame, given to `FluxFrame::set_spec_frame` or `SpecFluxFrame::new` and returned by `dsb_spec_frame`.
A description of such a `FluxFrame` used to be read without its `DSBSpecFrame`, and one of such a `SpecFluxFrame` was an error.
