# User guide provenance

This file is not part of the rendered documentation.
It records where the guide in `starlink_ast::guide` came from, so that a later change to the C library's guide can be found and carried over.

## Source

- SUN/211 version 211.34, from `sun_master.tex` in the `reference/starlink-ast` submodule at commit `c6c60753`, re-checked at `6691f492` (the v9.6.0 release), again at `d471b8a1` and again at `51123135`.
- Between `c6c60753` and `6691f492` the only changes to `sun_master.tex` were the document date and the release-notes appendix, which lie after the last ported section, so no chapter changed.
- Between `6691f492` and `73965fec` `sun_master.tex` did not change.
- Between `73965fec` and `8f08a9bd` `sun_master.tex` did not change.
- Between `8f08a9bd` and `fe003adc` `sun_master.tex` did not change.
- Between `fe003adc` and `bd21b6d2` `sun_master.tex` did not change.
- Between `bd21b6d2` and `9b7bba62` `sun_master.tex` did not change.
- Between `9b7bba62` and `25a8d20c` `sun_master.tex` did not change.
- Between `25a8d20c` and `f0b825e2` `sun_master.tex` did not change.
- Between `f0b825e2` and `7e348462` `sun_master.tex` did not change.
- Between `7e348462` and `68ece4ad` the only change to `sun_master.tex` was a new subsubsection, Strings Returned by AST Functions, in the section AST Objects within Multi-threaded Applications.
  It says that a returned string belongs to the calling thread and is freed when that thread exits, which has no counterpart here, since a returned `String` belongs to the caller.
- Between `68ece4ad` and `c0962e3d` four passages of `sun_master.tex` changed, and the same passages here follow them: in `guide::foreign_fits` the NAXIS keyword among those that help a write, and in `guide::fits_wcs` the size of an axis beyond NAXIS, the choice of LONPOLE and LATPOLE, and the meaning of the AIPS GLS projection.
- Between `c0962e3d` and `9b6bbab0` `sun_master.tex` did not change.
- Between `9b6bbab0` and `591b351c` three passages of `sun_master.tex` changed, and the same passages of `guide::fits_wcs` follow them: the use of CUNIT for celestial axes, user defined fiducial points, and writing a FrameSet with a SIP distortion.
- Between `591b351c` and `77e916f2` (the v9.7.0 release) the only changes to `sun_master.tex` were the document date and the release-notes appendix.
- Only the C edition is ported: text inside `f+` … `f-` blocks is the Fortran edition's and is ignored, as `selectfc` does.
- The section Reading and writing ASDF WCS descriptions (YamlChan) at the end of `guide::channels` has no counterpart in `sun_master.tex`, which does not describe the class beyond its reference entry and a sentence in Input/Output Facilities; it is written for the Rust API and so has no row below.

On an upstream sync, `git -C reference/starlink-ast diff 6691f492..<new pin> -- sun_master.tex` shows what changed, and the section table below says where each changed section lives in the guide.

`sections.tsv` lists the C edition's `\section` and `\subsection` headings (line, level, title) between the Introduction and the Release Notes.
It was generated with:

```shell
perl -ne 'BEGIN{$s=1} if(/^[fc]\+ *$/){$s=/^c\+/?1:0; next} if(/^[fc]- *$/){$s=1; next} if($s && $.>=97 && $.<=18672 && /^\s*\\(sub)?section\*?\{(.*)\}\s*$/){my($l,$t)=($1?"2":"1",$2); $t=~s/\\x?label\{[^}]*\}//g; $t=~s/\\ldots/.../g; $t=~s/\\_/_/g; $t=~s/``|'"''"'/"/g; $t=~s/---/ — /g; print "$.\t$l\t$t\n"}' \
    reference/starlink-ast/sun_master.tex > crates/starlink-ast/src/guide/sections.tsv
```

## Figures

`figures/*.svg` are converted from the PDFs in `reference/starlink-ast/sun211_figures/` with Poppler's `pdftocairo`:

```shell
conda create -y -p <scratch>/poppler -c conda-forge poppler
<scratch>/poppler/bin/pdftocairo -svg reference/starlink-ast/sun211_figures/<name>.pdf crates/starlink-ast/src/guide/figures/<name>.svg
```

`gridplot.svg` and `overgrid.svg` are converted from the color PDFs; SUN/211 prints the black-and-white `gridplot_bw.pdf` and `overgrid_bw.pdf`, in which the grid plot is a raster image.
A chapter refers to a figure with an ordinary Markdown image, `![caption](figures/<name>.svg)`.
The build script copies each chapter into `$OUT_DIR/guide/` with every such link replaced by a `data:` URI holding the SVG, and the chapter's module documentation is that copy, so the figures travel inside the rendered pages.

## Sections

Each row's fate is one of:

- `guide::<chapter>` or `guide::<chapter>#<anchor>`: the chapter or heading it became;
- `merged into guide::<chapter>[#<anchor>]`: its content is part of another heading;
- `dropped: <reason>`;
- `pending`: not yet ported.

The `test_guide` gate checks that every row of `sections.tsv` has a row here and counts the `pending` ones.

| line | title | fate |
|---:|---|---|
| 97 | Introduction | guide::intro |
| 110 | &nbsp;&nbsp;What Problems Does AST Tackle? | guide::intro#what-problems-does-ast-tackle |
| 187 | &nbsp;&nbsp;Other Design Objectives | guide::intro#other-design-objectives |
| 277 | &nbsp;&nbsp;What Does "AST" Stand For? | guide::intro#what-does-ast-stand-for |
| 286 | Overview of AST Concepts | guide::concepts |
| 292 | &nbsp;&nbsp;Relationships Between Coordinate Systems | guide::concepts#relationships-between-coordinate-systems |
| 334 | &nbsp;&nbsp;Mappings Available | guide::concepts#mappings-available |
| 399 | &nbsp;&nbsp;Compound Mappings | guide::concepts#compound-mappings |
| 482 | &nbsp;&nbsp;Representing Coordinate Systems | guide::concepts#representing-coordinate-systems |
| 573 | &nbsp;&nbsp;Networks of Coordinate Systems | guide::concepts#networks-of-coordinate-systems |
| 619 | &nbsp;&nbsp;Input/Output Facilities | guide::concepts#inputoutput-facilities |
| 681 | &nbsp;&nbsp;Producing Graphical Output | guide::concepts#producing-graphical-output |
| 750 | How To... | guide::howto |
| 767 | &nbsp;&nbsp;... Obtain and Install AST | merged into guide::cargo |
| 777 | &nbsp;&nbsp;... Structure an AST Program | guide::howto#-structure-an-ast-program |
| 841 | &nbsp;&nbsp;... Build an AST Program | merged into guide::cargo |
| 899 | &nbsp;&nbsp;... Read a WCS Calibration from a Dataset | guide::howto#-read-a-wcs-calibration-from-a-dataset |
| 1016 | &nbsp;&nbsp;... Validate WCS Information | guide::howto#-validate-wcs-information |
| 1071 | &nbsp;&nbsp;... Display AST Data | guide::howto#-display-ast-data |
| 1106 | &nbsp;&nbsp;... Convert Between Pixel and World Coordinates | guide::howto#-convert-between-pixel-and-world-coordinates |
| 1182 | &nbsp;&nbsp;... Test if a WCS is a Celestial Coordinate System | guide::howto#-test-if-a-wcs-is-a-celestial-coordinate-system |
| 1245 | &nbsp;&nbsp;... Test if a WCS is a Spectral Coordinate System | guide::howto#-test-if-a-wcs-is-a-spectral-coordinate-system |
| 1263 | &nbsp;&nbsp;... Format Coordinates for Display | guide::howto#-format-coordinates-for-display |
| 1338 | &nbsp;&nbsp;... Display Coordinates as they are Transformed | guide::howto#-display-coordinates-as-they-are-transformed |
| 1401 | &nbsp;&nbsp;... Read Coordinates Entered by a User | guide::howto#-read-coordinates-entered-by-a-user |
| 1565 | &nbsp;&nbsp;... Create a New WCS Calibration | guide::howto#-create-a-new-wcs-calibration |
| 1668 | &nbsp;&nbsp;... Modify a WCS Calibration | guide::howto#-modify-a-wcs-calibration |
| 1882 | &nbsp;&nbsp;... Write a Modified WCS Calibration to a Dataset | guide::howto#-write-a-modified-wcs-calibration-to-a-dataset |
| 2138 | &nbsp;&nbsp;... Display a Graphical Coordinate Grid | guide::howto#-display-a-graphical-coordinate-grid |
| 2409 | &nbsp;&nbsp;... Switch to Plot a Different Celestial Coordinate Grid | guide::howto#-switch-to-plot-a-different-celestial-coordinate-grid |
| 2466 | &nbsp;&nbsp;... Give a User Control Over the Appearance of a Plot | guide::howto#-give-a-user-control-over-the-appearance-of-a-plot |
| 2587 | An AST Object Primer | guide::objects |
| 2631 | &nbsp;&nbsp;AST Objects | guide::objects#ast-objects |
| 2648 | &nbsp;&nbsp;Object Creation and Pointers | guide::objects#object-creation |
| 2733 | &nbsp;&nbsp;The Object Hierarchy | guide::objects#the-object-hierarchy |
| 2808 | &nbsp;&nbsp;Displaying Objects | guide::objects#displaying-objects |
| 2884 | &nbsp;&nbsp;Getting Attribute Values | guide::objects#getting-attribute-values |
| 3011 | &nbsp;&nbsp;Setting Attribute Values | guide::objects#setting-attribute-values |
| 3240 | &nbsp;&nbsp;Testing, Clearing and Defaulting Attributes | guide::objects#testing-clearing-and-defaulting-attributes |
| 3340 | &nbsp;&nbsp;Transforming Coordinates | guide::objects#transforming-coordinates |
| 3541 | &nbsp;&nbsp;Managing Object Pointers | guide::objects#disposing-of-objects |
| 3609 | &nbsp;&nbsp;AST Pointer Contexts — Begin and End | dropped: C pointer contexts; Rust objects are dropped by their owner |
| 3723 | &nbsp;&nbsp;Exporting, Importing and Exempting AST Pointers | dropped: C pointer contexts; Rust objects are dropped by their owner |
| 3832 | &nbsp;&nbsp;AST Objects within Multi-threaded Applications | guide::objects#ast-objects-within-multi-threaded-applications |
| 3923 | &nbsp;&nbsp;Copying Objects | guide::objects#copying-objects |
| 3983 | &nbsp;&nbsp;C Pointer Types | dropped: C pointer types |
| 4100 | &nbsp;&nbsp;Error Detection | guide::objects#error-detection |
| 4360 | &nbsp;&nbsp;Sharing the Error Status | dropped: C global error status; errors are returned values |
| 4397 | Inter-Relating Coordinate Systems (Mappings) | guide::mappings |
| 4412 | &nbsp;&nbsp;The Mapping Class | guide::mappings#the-mapping-class |
| 4464 | &nbsp;&nbsp;The Mapping Model | guide::mappings#the-mapping-model |
| 4473 | &nbsp;&nbsp;Changing Attributes of a Mapping | guide::mappings#changing-attributes-of-a-mapping |
| 4496 | &nbsp;&nbsp;Input and Output Coordinate Numbers | guide::mappings#input-and-output-coordinate-numbers |
| 4553 | &nbsp;&nbsp;Forward and Inverse Transformations | guide::mappings#forward-and-inverse-transformations |
| 4575 | &nbsp;&nbsp;Inverting Mappings | guide::mappings#inverting-mappings |
| 4639 | &nbsp;&nbsp;Finding the Rate of Change of a Mapping Output | guide::mappings#finding-the-rate-of-change-of-a-mapping-output |
| 4654 | &nbsp;&nbsp;Reporting Coordinate Transformations | guide::mappings#reporting-coordinate-transformations |
| 4689 | &nbsp;&nbsp;Handling Missing (Bad) Coordinate Values | guide::mappings#handling-missing-bad-coordinate-values |
| 4778 | &nbsp;&nbsp;Example — the UnitMap | guide::mappings#example--the-unitmap |
| 4827 | &nbsp;&nbsp;Example — the PermMap | guide::mappings#example--the-permmap |
| 5065 | Compound Mappings (CmpMaps) | guide::cmpmaps |
| 5076 | &nbsp;&nbsp;Combining Mappings in Series | guide::cmpmaps#combining-mappings-in-series |
| 5171 | &nbsp;&nbsp;Combining Mappings in Parallel | guide::cmpmaps#combining-mappings-in-parallel |
| 5227 | &nbsp;&nbsp;The Component Mappings | guide::cmpmaps#the-component-mappings |
| 5270 | &nbsp;&nbsp;Creating More Complex Mappings | guide::cmpmaps#creating-more-complex-mappings |
| 5328 | &nbsp;&nbsp;Example — Transforming Between Two Calibrated Images | guide::cmpmaps#example--transforming-between-two-calibrated-images |
| 5400 | &nbsp;&nbsp;Over-Complex Compound Mappings | guide::cmpmaps#over-complex-compound-mappings |
| 5448 | &nbsp;&nbsp;Simplifying Compound Mappings | guide::cmpmaps#simplifying-compound-mappings |
| 5575 | Representing Coordinate Systems (Frames) | guide::frames |
| 5591 | &nbsp;&nbsp;The Frame Model | guide::frames#the-frame-model |
| 5612 | &nbsp;&nbsp;Creating a Frame | guide::frames#creating-a-frame |
| 5652 | &nbsp;&nbsp;Using a Frame as a Mapping | guide::frames#using-a-frame-as-a-mapping |
| 5718 | &nbsp;&nbsp;Frame Axis Attributes | guide::frames#frame-axis-attributes |
| 5844 | &nbsp;&nbsp;Frame Attributes | guide::frames#frame-attributes |
| 5945 | &nbsp;&nbsp;Formatting Axis Values | guide::frames#formatting-axis-values |
| 6094 | &nbsp;&nbsp;Normalising Frame Coordinates | guide::frames#normalizing-frame-coordinates |
| 6188 | &nbsp;&nbsp;Reading Formatted Axis Values | guide::frames#reading-formatted-axis-values |
| 6620 | &nbsp;&nbsp;Permuting Frame Axes | guide::frames#permuting-frame-axes |
| 6675 | &nbsp;&nbsp;Selecting Frame Axes | guide::frames#selecting-frame-axes |
| 6816 | &nbsp;&nbsp;Calculating Distances, Angles and Offsets | guide::frames#calculating-distances-angles-and-offsets |
| 7058 | &nbsp;&nbsp;The Domain Attribute | guide::frames#the-domain-attribute |
| 7196 | &nbsp;&nbsp;Conventions for Domain Names | guide::frames#conventions-for-domain-names |
| 7290 | &nbsp;&nbsp;The Unit Attribute | guide::frames#the-unit-attribute |
| 7599 | Celestial Coordinate Systems (SkyFrames) | guide::skyframes |
| 7607 | &nbsp;&nbsp;The SkyFrame Model | guide::skyframes#the-skyframe-model |
| 7650 | &nbsp;&nbsp;Creating a SkyFrame | guide::skyframes#creating-a-skyframe |
| 7686 | &nbsp;&nbsp;Specifying a Particular Celestial Coordinate System | guide::skyframes#specifying-a-particular-celestial-coordinate-system |
| 7730 | &nbsp;&nbsp;Attributes which Qualify Celestial Coordinate Systems | guide::skyframes#attributes-which-qualify-celestial-coordinate-systems |
| 7826 | &nbsp;&nbsp;Using Default SkyFrame Attributes | guide::skyframes#using-default-skyframe-attributes |
| 7922 | &nbsp;&nbsp;Formatting Celestial Coordinates | guide::skyframes#formatting-celestial-coordinates |
| 8033 | &nbsp;&nbsp;Reading Formatted Celestial Coordinates | guide::skyframes#reading-formatted-celestial-coordinates |
| 8265 | &nbsp;&nbsp;Representing Offsets from a Specified Sky Position | guide::skyframes#representing-offsets-from-a-specified-sky-position |
| 8293 | Spectral Coordinate Systems (SpecFrames) | guide::specframes |
| 8300 | &nbsp;&nbsp;The SpecFrame Model | guide::specframes#the-specframe-model |
| 8315 | &nbsp;&nbsp;Creating a SpecFrame | guide::specframes#creating-a-specframe |
| 8352 | &nbsp;&nbsp;Specifying a Particular Spectral Coordinate System | guide::specframes#specifying-a-particular-spectral-coordinate-system |
| 8384 | &nbsp;&nbsp;Attributes which Qualify Spectral Coordinate Systems | guide::specframes#attributes-which-qualify-spectral-coordinate-systems |
| 8461 | &nbsp;&nbsp;Using Default SpecFrame Attributes | guide::specframes#using-default-specframe-attributes |
| 8586 | &nbsp;&nbsp;Creating Spectral Cubes | guide::specframes#creating-spectral-cubes |
| 8661 | &nbsp;&nbsp;Handling Dual-Sideband Spectra | guide::specframes#handling-dual-sideband-spectra |
| 9105 | Time Systems (TimeFrames) | guide::timeframes |
| 9111 | &nbsp;&nbsp;The TimeFrame Model | guide::timeframes#the-timeframe-model |
| 9131 | &nbsp;&nbsp;Creating a TimeFrame | guide::timeframes#creating-a-timeframe |
| 9167 | &nbsp;&nbsp;Specifying a Particular Time System | guide::timeframes#specifying-a-particular-time-system |
| 9201 | &nbsp;&nbsp;Attributes which Qualify Time Coordinate Systems | guide::timeframes#attributes-which-qualify-time-coordinate-systems |
| 9256 | Compound Frames (CmpFrames) | guide::cmpframes |
| 9270 | &nbsp;&nbsp;Creating a CmpFrame | guide::cmpframes#creating-a-cmpframe |
| 9338 | &nbsp;&nbsp;The Attributes of a CmpFrame | guide::cmpframes#the-attributes-of-a-cmpframe |
| 9395 | An Introduction to Coordinate System Conversions | guide::conversions |
| 9405 | &nbsp;&nbsp;Converting between Celestial Coordinate Systems | guide::conversions#converting-between-celestial-coordinate-systems |
| 9716 | &nbsp;&nbsp;Converting between Spectral Coordinate Systems | guide::conversions#converting-between-spectral-coordinate-systems |
| 9892 | &nbsp;&nbsp;Converting between Time Coordinate Systems | guide::conversions#converting-between-time-coordinate-systems |
| 9897 | &nbsp;&nbsp;Handling SkyFrame Axis Permutations | guide::conversions#handling-skyframe-axis-permutations |
| 10001 | &nbsp;&nbsp;Converting Between Frames | guide::conversions#converting-between-frames |
| 10135 | &nbsp;&nbsp;The Choice of Alignment System | guide::conversions#the-choice-of-alignment-system |
| 10192 | Coordinate System Networks (FrameSets) | guide::framesets |
| 10243 | &nbsp;&nbsp;The FrameSet Model | guide::framesets#the-frameset-model |
| 10278 | &nbsp;&nbsp;Creating a FrameSet | guide::framesets#creating-a-frameset |
| 10339 | &nbsp;&nbsp;Adding New Frames to a FrameSet | guide::framesets#adding-new-frames-to-a-frameset |
| 10491 | &nbsp;&nbsp;The Base and Current Frames | guide::framesets#the-base-and-current-frames |
| 10547 | &nbsp;&nbsp;Referring to the Base and Current Frames | guide::framesets#referring-to-the-base-and-current-frames |
| 10602 | &nbsp;&nbsp;Using a FrameSet as a Mapping | guide::framesets#using-a-frameset-as-a-mapping |
| 10682 | &nbsp;&nbsp;Extracting a Mapping from a FrameSet | guide::framesets#extracting-a-mapping-from-a-frameset |
| 10760 | &nbsp;&nbsp;Using a FrameSet as a Frame | guide::framesets#using-a-frameset-as-a-frame |
| 10828 | &nbsp;&nbsp;Extracting a Frame from a FrameSet | guide::framesets#extracting-a-frame-from-a-frameset |
| 10863 | &nbsp;&nbsp;Removing a Frame from a FrameSet | guide::framesets#removing-a-frame-from-a-frameset |
| 10924 | Higher Level Operations on FrameSets | guide::frameset_ops |
| 10927 | &nbsp;&nbsp;Creating FrameSets with astConvert | guide::frameset_ops#creating-framesets-by-conversion |
| 11077 | &nbsp;&nbsp;Converting between FrameSet Coordinate Systems | guide::frameset_ops#converting-between-frameset-coordinate-systems |
| 11303 | &nbsp;&nbsp;Example — Registering Two Images | guide::frameset_ops#example--registering-two-images |
| 11484 | &nbsp;&nbsp;Re-Defining a FrameSet Coordinate System | guide::frameset_ops#re-defining-a-frameset-coordinate-system |
| 11588 | &nbsp;&nbsp;Example — Binning an Image | guide::frameset_ops#example--binning-an-image |
| 11699 | &nbsp;&nbsp;Maintaining the Integrity of FrameSets | guide::frameset_ops#maintaining-the-integrity-of-framesets |
| 11907 | &nbsp;&nbsp;Merging FrameSets | guide::frameset_ops#merging-framesets |
| 12022 | Saving and Restoring Objects (Channels) | guide::channels |
| 12045 | &nbsp;&nbsp;The Channel Model | guide::channels#the-channel-model |
| 12082 | &nbsp;&nbsp;Creating a Channel | guide::channels#creating-a-channel |
| 12155 | &nbsp;&nbsp;Writing Objects to a Channel | guide::channels#writing-objects-to-a-channel |
| 12215 | &nbsp;&nbsp;Reading Objects from a Channel | guide::channels#reading-objects-from-a-channel |
| 12274 | &nbsp;&nbsp;Saving and Restoring Multiple Objects | guide::channels#saving-and-restoring-multiple-objects |
| 12303 | &nbsp;&nbsp;Validating Input | guide::channels#validating-input |
| 12366 | &nbsp;&nbsp;Storing an ID String with an Object | guide::channels#storing-an-id-string-with-an-object |
| 12434 | &nbsp;&nbsp;The Textual Output Format | guide::channels#the-textual-output-format |
| 12576 | &nbsp;&nbsp;Controlling the Amount of Output | guide::channels#controlling-the-amount-of-output |
| 12720 | &nbsp;&nbsp;Controlling Commenting | guide::channels#controlling-commenting |
| 12765 | &nbsp;&nbsp;Editing Textual Output | guide::channels#editing-textual-output |
| 12827 | &nbsp;&nbsp;Mixing Objects with other Text | guide::channels#mixing-objects-with-other-text |
| 12906 | &nbsp;&nbsp;Reading Objects from Files | guide::channels#reading-objects-from-files |
| 13086 | &nbsp;&nbsp;Writing Objects to Files | guide::channels#writing-objects-to-files |
| 13249 | &nbsp;&nbsp;Reading and Writing Objects to other Places | guide::channels#reading-and-writing-objects-to-other-places |
| 13279 | Storing AST Objects in FITS Headers (FitsChans) | guide::fitschans |
| 13308 | &nbsp;&nbsp;The Native FITS Encoding | guide::fitschans#the-native-fits-encoding |
| 13335 | &nbsp;&nbsp;The FitsChan Model | guide::fitschans#the-fitschan-model |
| 13475 | &nbsp;&nbsp;Creating a FitsChan | guide::fitschans#creating-a-fitschan |
| 13531 | &nbsp;&nbsp;Addressing Cards in a FitsChan | guide::fitschans#addressing-cards-in-a-fitschan |
| 13648 | &nbsp;&nbsp;Writing Native Objects to a FitsChan | guide::fitschans#writing-native-objects-to-a-fitschan |
| 13742 | &nbsp;&nbsp;Extracting Individual Cards from a FitsChan | guide::fitschans#extracting-individual-cards-from-a-fitschan |
| 13825 | &nbsp;&nbsp;The Native FitsChan Output Format | guide::fitschans#the-native-fitschan-output-format |
| 13920 | &nbsp;&nbsp;Adding Individual Cards to a FitsChan | guide::fitschans#adding-individual-cards-to-a-fitschan |
| 14021 | &nbsp;&nbsp;Adding Concatenated Cards to a FitsChan | guide::fitschans#adding-concatenated-cards-to-a-fitschan |
| 14074 | &nbsp;&nbsp;Reading Native Objects From a FitsChan | guide::fitschans#reading-native-objects-from-a-fitschan |
| 14166 | &nbsp;&nbsp;Saving and Restoring Multiple Objects in a FitsChan | guide::fitschans#saving-and-restoring-multiple-objects-in-a-fitschan |
| 14186 | &nbsp;&nbsp;Mixing Native Objects with Other FITS Cards | guide::fitschans#mixing-native-objects-with-other-fits-cards |
| 14206 | &nbsp;&nbsp;Finding and Changing Cards in a FitsChan | guide::fitschans#finding-and-changing-cards-in-a-fitschan |
| 14369 | &nbsp;&nbsp;Source and Sink Functions for FitsChans | guide::fitschans#sources-and-sinks-for-fitschans |
| 14485 | Using Foreign FITS Encodings | guide::foreign_fits |
| 14500 | &nbsp;&nbsp;The Foreign FITS Encodings | guide::foreign_fits#the-foreign-fits-encodings |
| 14585 | &nbsp;&nbsp;Limitations of Foreign Encodings | guide::foreign_fits#limitations-of-foreign-encodings |
| 14644 | &nbsp;&nbsp;Identifying Foreign Encodings on Input | guide::foreign_fits#identifying-foreign-encodings-on-input |
| 14802 | &nbsp;&nbsp;Reading Foreign WCS Information from a FITS Header | guide::foreign_fits#reading-foreign-wcs-information-from-a-fits-header |
| 14955 | &nbsp;&nbsp;Removing WCS Information from FITS Headers — the Destructive Read | guide::foreign_fits#removing-wcs-information-from-fits-headers--the-destructive-read |
| 15069 | &nbsp;&nbsp;Propagating WCS Information through Data Processing Steps | guide::foreign_fits#propagating-wcs-information-through-data-processing-steps |
| 15114 | &nbsp;&nbsp;Writing Foreign WCS Information to a FITS Header | guide::foreign_fits#writing-foreign-wcs-information-to-a-fits-header |
| 15299 | Storing AST Objects as XML (XmlChan) | guide::channels#storing-ast-objects-as-xml-xmlchan |
| 15412 | &nbsp;&nbsp;Reading IVOA Space-Time-Coordinates XML (STC-X) Descriptions | guide::channels#reading-ivoa-space-time-coordinates-xml-stc-x-descriptions |
| 15434 | Reading and writing STC-S descriptions (StcsChans) | guide::channels#reading-and-writing-stc-s-descriptions-stcschans |
| 15448 | Creating Your Own Private Mappings (IntraMaps) | guide::intramaps |
| 15450 | &nbsp;&nbsp;The Need for Extensibility | guide::intramaps#the-need-for-extensibility |
| 15477 | &nbsp;&nbsp;The IntraMap Model | guide::intramaps#the-intramap-model |
| 15507 | &nbsp;&nbsp;Limitations of IntraMaps | guide::intramaps#limitations-of-intramaps |
| 15581 | &nbsp;&nbsp;Writing a Transformation Function | guide::intramaps#writing-a-transformation |
| 15783 | &nbsp;&nbsp;Registering a Transformation Function | merged into guide::intramaps#writing-a-transformation |
| 15947 | &nbsp;&nbsp;Creating an IntraMap | guide::intramaps#creating-an-intramap |
| 16042 | &nbsp;&nbsp;Restricted Implementations of Transformation Functions | guide::intramaps#restricted-implementations-of-transformations |
| 16159 | &nbsp;&nbsp;Variable Numbers of Coordinates | guide::intramaps#variable-numbers-of-coordinates |
| 16273 | &nbsp;&nbsp;Adapting a Transformation Function to Individual IntraMaps | guide::intramaps#adapting-a-transformation-to-individual-intramaps |
| 16361 | &nbsp;&nbsp;Simplifying IntraMaps | guide::intramaps#simplifying-intramaps |
| 16608 | &nbsp;&nbsp;Writing and Reading IntraMaps | guide::intramaps#writing-and-reading-intramaps |
| 16684 | &nbsp;&nbsp;Managing Transformation Functions in Libraries | guide::intramaps#managing-transformations-in-libraries |
| 16807 | Producing Graphical Output (Plots) | guide::plots |
| 16815 | &nbsp;&nbsp;The Plot Model | guide::plots#the-plot-model |
| 16858 | &nbsp;&nbsp;Plotting Symbols | guide::plots#plotting-symbols |
| 16921 | &nbsp;&nbsp;Plotting Geodesic Curves | guide::plots#plotting-geodesic-curves |
| 17040 | &nbsp;&nbsp;Plotting Curves Parallel to Axes | guide::plots#plotting-curves-parallel-to-axes |
| 17108 | &nbsp;&nbsp;Plotting Generalized Curves | guide::plots#plotting-generalized-curves |
| 17144 | &nbsp;&nbsp;Clipping | guide::plots#clipping |
| 17220 | &nbsp;&nbsp;Using a Plot as a Mapping | guide::plots#using-a-plot-as-a-mapping |
| 17275 | &nbsp;&nbsp;Using a Plot as a Frame | guide::plots#using-a-plot-as-a-frame |
| 17303 | &nbsp;&nbsp;Regions of Valid Physical Coordinates | guide::plots#regions-of-valid-physical-coordinates |
| 17327 | &nbsp;&nbsp;Plotting Borders | guide::plots#plotting-borders |
| 17399 | &nbsp;&nbsp;Plotting Text | guide::plots#plotting-text |
| 17476 | &nbsp;&nbsp;Plotting a Grid | guide::plots#plotting-a-grid |
| 17517 | &nbsp;&nbsp;Controlling the Appearance of Sub-strings | guide::plots#controlling-the-appearance-of-sub-strings |
| 17557 | &nbsp;&nbsp;Producing Logarithmic Axes | guide::plots#producing-logarithmic-axes |
| 17606 | &nbsp;&nbsp;Choosing a Graphics Package | guide::plots#choosing-a-graphics-package |
| 17662 | Compiling and Linking Software that Uses AST | guide::cargo |
| 17673 | &nbsp;&nbsp;Accessing the "ast.h" Header File | dropped: C build mechanics; see guide::cargo |
| 17760 | &nbsp;&nbsp;Linking with AST Facilities | dropped: C build mechanics; see guide::cargo |
| 17837 | &nbsp;&nbsp;Building ADAM Applications that Use AST | dropped: C build mechanics; see guide::cargo |
| 17878 | The AST Class Hierarchy | dropped: reference material generated by rustdoc |
| 17954 | AST Function Descriptions | dropped: reference material generated by rustdoc |
| 17967 | AST Attribute Descriptions | dropped: reference material generated by rustdoc |
| 17978 | AST Class Descriptions | dropped: reference material generated by rustdoc |
| 17989 | UNIX Command Descriptions | dropped: reference material generated by rustdoc |
| 18006 | AST Memory Management and Utility Functions | dropped: reference material generated by rustdoc |
| 18065 | FITS-WCS Coverage | guide::fits_wcs |
| 18103 | &nbsp;&nbsp;Paper I - General Linear Coordinates | guide::fits_wcs#paper-i---general-linear-coordinates |
| 18270 | &nbsp;&nbsp;Paper II - Celestial Coordinates | guide::fits_wcs#paper-ii---celestial-coordinates |
| 18502 | &nbsp;&nbsp;Paper III - Spectral Coordinates | guide::fits_wcs#paper-iii---spectral-coordinates |
| 18629 | &nbsp;&nbsp;Paper IV - Coordinate Distortions | guide::fits_wcs#paper-iv---coordinate-distortions |

## Authorship

Each chapter's commit is credited from `git blame` on its line range, computed by `cargo run -p audit-tools --bin guide-authors -- <start> <end>`.
A writer with 10% or more of the counted lines is credited, the larger share as author.

| chapter | lines | author | co-author |
|---|---|---|---|
| intro | 97–285 | Rodney Warren-Smith | David Berry |
| concepts | 286–749 | Rodney Warren-Smith | David Berry |
| howto | 750–2586 | Rodney Warren-Smith | David Berry |
| objects | 2587–4386 | Rodney Warren-Smith | |
| mappings | 4387–5054 | Rodney Warren-Smith | |
| cmpmaps | 5055–5564 | Rodney Warren-Smith | |
| frames | 5565–7588 | Rodney Warren-Smith | David Berry |
| skyframes | 7589–8282 | Rodney Warren-Smith | David Berry |
| specframes | 8283–9094 | David Berry | |
| timeframes | 9095–9245 | David Berry | |
| cmpframes | 9246–9384 | David Berry | |
| conversions | 9385–10181 | Rodney Warren-Smith | David Berry |
| framesets | 10182–10913 | Rodney Warren-Smith | |
| frameset_ops | 10914–12011 | Rodney Warren-Smith | |
| channels | 12012–13268, 15289–15401, 15424–15437 | Rodney Warren-Smith | David Berry |
| fitschans | 13269–14474 | Rodney Warren-Smith | David Berry |
| foreign_fits | 14475–15288 | Rodney Warren-Smith | David Berry |
| intramaps | 15438–16796 | Rodney Warren-Smith | |
| plots | 16797–17651 | Rodney Warren-Smith | David Berry |
| fits_wcs | 18055–18670 | David Berry | |
